//! The document kito works on: a project of collections, folders and requests, saved as JSON.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// An HTTP method.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
            Method::Head => "HEAD",
            Method::Options => "OPTIONS",
        }
    }
}

/// A row of a name/value table, such as a query parameter or a header.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Param {
    pub enabled: bool,
    pub name: String,
    pub value: String,
}

impl Default for Param {
    fn default() -> Param {
        Param {
            enabled: true,
            name: String::new(),
            value: String::new(),
        }
    }
}

/// What a request sends as its body.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Text,
    Form,
}

impl BodyKind {
    /// The content type sent with the body, unless the headers set one.
    pub fn content_type(self) -> Option<&'static str> {
        match self {
            BodyKind::None => None,
            BodyKind::Json => Some("application/json"),
            BodyKind::Text => Some("text/plain; charset=utf-8"),
            BodyKind::Form => Some("application/x-www-form-urlencoded"),
        }
    }
}

/// One request: everything needed to send it, and how it is listed in the tree.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Request {
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub method: Method,
    pub url: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub headers: Vec<Param>,
    #[serde(default)]
    pub body_kind: BodyKind,
    #[serde(default)]
    pub body: String,
}

impl Request {
    pub fn new(name: impl Into<String>, method: Method, url: impl Into<String>) -> Request {
        Request {
            id: 0,
            name: name.into(),
            method,
            url: url.into(),
            params: Vec::new(),
            headers: Vec::new(),
            body_kind: BodyKind::None,
            body: String::new(),
        }
    }
}

/// A folder that may hold requests and further folders: a collection is a folder at the root.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub children: Vec<Node>,
}

impl Folder {
    pub fn new(id: u64, name: impl Into<String>) -> Folder {
        Folder {
            id,
            name: name.into(),
            children: Vec::new(),
        }
    }
}

/// An entry of the tree.
///
/// Folders are tried first when reading, and a request has no `children`, so the two never read as
/// each other.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Node {
    Folder(Folder),
    Request(Request),
}

impl Node {
    pub fn id(&self) -> u64 {
        match self {
            Node::Folder(folder) => folder.id,
            Node::Request(request) => request.id,
        }
    }
}

/// Everything kito has stored: one project.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Workspace {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_project")]
    pub name: String,
    /// The next id handed out; ids name nodes and the tabs that show them.
    #[serde(default)]
    pub next_id: u64,
    #[serde(default)]
    pub tree: Vec<Node>,
}

fn default_version() -> u32 {
    1
}

fn default_project() -> String {
    "kito".to_string()
}

impl Default for Workspace {
    /// A project that explains the shape of the window on first launch.
    fn default() -> Workspace {
        let mut workspace = Workspace {
            version: default_version(),
            name: "kito".to_string(),
            next_id: 1,
            tree: Vec::new(),
        };

        let auth = workspace.alloc_id();
        let v1 = workspace.alloc_id();
        let admin = workspace.alloc_id();
        let public = workspace.alloc_id();

        let mut echo = Request::new("Echo", Method::Get, "https://httpbin.org/get");
        echo.id = workspace.alloc_id();
        echo.params.push(Param {
            name: "hello".to_string(),
            value: "kito".to_string(),
            ..Param::default()
        });
        echo.headers.push(Param {
            name: "Accept".to_string(),
            value: "application/json".to_string(),
            ..Param::default()
        });

        let mut post = Request::new("Post JSON", Method::Post, "https://httpbin.org/post");
        post.id = workspace.alloc_id();
        post.body_kind = BodyKind::Json;
        post.body = "{\n  \"name\": \"kito\",\n  \"ok\": true\n}".to_string();

        let mut users = Request::new("Users", Method::Get, "https://httpbin.org/uuid");
        users.id = workspace.alloc_id();
        users.params.push(Param {
            name: "page".to_string(),
            value: "1".to_string(),
            ..Param::default()
        });

        let mut status = Request::new("Status", Method::Get, "https://httpbin.org/status/204");
        status.id = workspace.alloc_id();

        let mut delete = Request::new("Delete", Method::Delete, "https://httpbin.org/delete");
        delete.id = workspace.alloc_id();

        workspace.insert(
            None,
            Node::Folder(Folder {
                id: auth,
                name: "Auth API".to_string(),
                children: vec![
                    Node::Folder(Folder {
                        id: v1,
                        name: "v1".to_string(),
                        children: vec![Node::Request(echo), Node::Request(post)],
                    }),
                    Node::Folder(Folder {
                        id: admin,
                        name: "admin".to_string(),
                        children: vec![Node::Request(users)],
                    }),
                ],
            }),
        );
        workspace.insert(
            None,
            Node::Folder(Folder {
                id: public,
                name: "Public".to_string(),
                children: vec![Node::Request(status), Node::Request(delete)],
            }),
        );

        workspace
    }
}

impl Workspace {
    /// Where the workspace is stored: `~/.kito/workspace.json`.
    pub fn path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".kito").join("workspace.json")
    }

    /// Reads the workspace, falling back to the starter project when there is none.
    pub fn load() -> Workspace {
        let path = Workspace::path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => return Workspace::default(),
        };
        match serde_json::from_str::<Workspace>(&text) {
            Ok(mut workspace) => {
                workspace.reseed();
                workspace
            }
            Err(error) => {
                eprintln!(
                    "kito: {} is not a usable workspace: {error}",
                    path.display()
                );
                // Keep the unreadable file instead of overwriting it with the starter project.
                let _ = fs::rename(&path, path.with_extension("json.bak"));
                Workspace::default()
            }
        }
    }

    /// Writes the workspace, creating the directory if needed.
    pub fn save(&self) -> io::Result<()> {
        let path = Workspace::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        // Write beside the file and rename, so an interrupted save never truncates the workspace.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)
    }

    /// Hands out an id no node has yet.
    pub fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Makes the counter higher than every id in the tree, as a file written by hand may not.
    fn reseed(&mut self) {
        let highest = highest_id(&self.tree).max(self.next_id);
        self.next_id = highest;
    }

    pub fn request(&self, id: u64) -> Option<&Request> {
        find(&self.tree, id)
    }

    pub fn request_mut(&mut self, id: u64) -> Option<&mut Request> {
        find_mut(&mut self.tree, id)
    }

    pub fn is_folder(&self, id: u64) -> bool {
        is_folder(&self.tree, id)
    }

    /// Adds `node` to the folder `parent`, or to the root when `None`.
    pub fn insert(&mut self, parent: Option<u64>, node: Node) -> bool {
        match parent {
            None => {
                self.tree.push(node);
                true
            }
            Some(id) => match children_mut(&mut self.tree, id) {
                Some(children) => {
                    children.push(node);
                    true
                }
                None => false,
            },
        }
    }

    /// Removes the node `id` wherever it is.
    pub fn remove(&mut self, id: u64) -> bool {
        remove_in(&mut self.tree, id)
    }

    pub fn request_count(&self) -> usize {
        count_requests(&self.tree)
    }

    /// Every request, in tree order, with its depth.
    pub fn flattened(&self) -> Vec<(usize, &Node)> {
        let mut rows = Vec::new();
        flatten(&self.tree, 0, &mut rows);
        rows
    }
}

fn flatten<'a>(nodes: &'a [Node], depth: usize, rows: &mut Vec<(usize, &'a Node)>) {
    for node in nodes {
        rows.push((depth, node));
        if let Node::Folder(folder) = node {
            flatten(&folder.children, depth + 1, rows);
        }
    }
}

fn find(nodes: &[Node], id: u64) -> Option<&Request> {
    for node in nodes {
        match node {
            Node::Request(request) if request.id == id => return Some(request),
            Node::Folder(folder) => {
                if let Some(found) = find(&folder.children, id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_mut(nodes: &mut [Node], id: u64) -> Option<&mut Request> {
    for node in nodes {
        match node {
            Node::Request(request) if request.id == id => return Some(request),
            Node::Folder(folder) => {
                if let Some(found) = find_mut(&mut folder.children, id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn is_folder(nodes: &[Node], id: u64) -> bool {
    for node in nodes {
        if let Node::Folder(folder) = node {
            if folder.id == id || is_folder(&folder.children, id) {
                return true;
            }
        }
    }
    false
}

fn children_mut(nodes: &mut [Node], id: u64) -> Option<&mut Vec<Node>> {
    for node in nodes {
        if let Node::Folder(folder) = node {
            if folder.id == id {
                return Some(&mut folder.children);
            }
            if let Some(children) = children_mut(&mut folder.children, id) {
                return Some(children);
            }
        }
    }
    None
}

fn remove_in(nodes: &mut Vec<Node>, id: u64) -> bool {
    if let Some(index) = nodes.iter().position(|node| node.id() == id) {
        nodes.remove(index);
        return true;
    }
    for node in nodes.iter_mut() {
        if let Node::Folder(folder) = node {
            if remove_in(&mut folder.children, id) {
                return true;
            }
        }
    }
    false
}

fn highest_id(nodes: &[Node]) -> u64 {
    let mut highest = 0;
    for node in nodes {
        highest = highest.max(node.id());
        if let Node::Folder(folder) = node {
            highest = highest.max(highest_id(&folder.children));
        }
    }
    highest
}

fn count_requests(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|node| match node {
            Node::Request(_) => 1,
            Node::Folder(folder) => count_requests(&folder.children),
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_survives_a_round_trip() {
        let workspace = Workspace::default();
        let text = serde_json::to_string(&workspace).unwrap();
        let back: Workspace = serde_json::from_str(&text).unwrap();
        assert_eq!(back.request_count(), 5);
        assert_eq!(back.tree.len(), 2);
        match &back.tree[0] {
            Node::Folder(folder) => assert_eq!(folder.children.len(), 2),
            Node::Request(_) => panic!("a folder should stay a folder"),
        }
    }

    #[test]
    fn folders_and_requests_stay_apart() {
        let folder = serde_json::to_value(Node::Folder(Folder::new(7, "F"))).unwrap();
        let request =
            serde_json::to_value(Node::Request(Request::new("R", Method::Post, "u"))).unwrap();
        assert!(matches!(
            serde_json::from_value::<Node>(folder).unwrap(),
            Node::Folder(_)
        ));
        assert!(matches!(
            serde_json::from_value::<Node>(request).unwrap(),
            Node::Request(_)
        ));
    }

    #[test]
    fn a_request_is_found_at_any_depth() {
        let workspace = Workspace::default();
        let id = workspace
            .flattened()
            .iter()
            .find_map(|(_, node)| match node {
                Node::Request(request) if request.name == "Users" => Some(request.id),
                _ => None,
            })
            .expect("the starter project has a Users request");
        assert_eq!(
            workspace.request(id).map(|r| r.name.as_str()),
            Some("Users")
        );

        let mut workspace = workspace;
        assert!(workspace.remove(id));
        assert!(workspace.request(id).is_none());
        assert_eq!(workspace.request_count(), 4);
    }

    #[test]
    fn ids_keep_growing_after_a_load() {
        let mut workspace = Workspace::default();
        let before = workspace.next_id;
        assert!(workspace.alloc_id() > before);
        let text = serde_json::to_string(&workspace).unwrap();
        let mut back: Workspace = serde_json::from_str(&text).unwrap();
        back.reseed();
        assert!(back.next_id >= before);
    }
}
