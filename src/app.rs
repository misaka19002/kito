//! The window: the project tree, the open requests as tabs, and the response.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Color, IconName, Theme, Ui, Waker};

use crate::http::{self, Outcome};
use crate::model::{BodyKind, Folder, Method, Node, Param, Request, Workspace};

/// How long a request may take before it is given up on.
const TIMEOUT: Duration = Duration::from_secs(30);
const SIDEBAR_MIN: f32 = 180.0;
const SIDEBAR_MAX: f32 = 520.0;
const EDITOR_MIN: f32 = 150.0;
const EDITOR_MAX: f32 = 640.0;
/// Below this width of the content pane the toolbar gives the URL field the row and puts Send
/// underneath, so it cannot be pushed off the edge.
const COMPACT: f32 = 560.0;
/// Width the split widget reserves for its draggable divider.
const SPLIT: f32 = 5.0;
/// Left inset per level of the tree.
const INDENT: f32 = 13.0;
/// Width the window's own buttons take at the start of the title row. The traffic lights are drawn
/// by the system over the content, ending about 74 px in, and the sidebar switch starts just past
/// them: winc's `first_button_x` takes the buttons' measured end and adds the gap between two
/// neighbours (16 px, less the room around the smaller icon). The same constant is used everywhere
/// so a headless render matches what the window shows.
const WINDOW_BUTTONS: f32 = 78.0;
/// Height of the title row, matching the strip the traffic lights sit in so the switch lines up
/// with them.
const TITLE_ROW: f32 = 30.0;

const METHODS: [(Method, &str); 7] = [
    (Method::Get, "GET"),
    (Method::Post, "POST"),
    (Method::Put, "PUT"),
    (Method::Patch, "PATCH"),
    (Method::Delete, "DELETE"),
    (Method::Head, "HEAD"),
    (Method::Options, "OPTIONS"),
];

const BODY_KINDS: [(BodyKind, &str); 4] = [
    (BodyKind::None, "None"),
    (BodyKind::Json, "JSON"),
    (BodyKind::Text, "Text"),
    (BodyKind::Form, "Form"),
];

const REQUEST_TABS: [(usize, &str); 3] = [(0, "Params"), (1, "Headers"), (2, "Body")];
const RESPONSE_TABS: [(usize, &str); 2] = [(0, "Body"), (1, "Headers")];

/// What an open tab remembers: which parts of it are showing, and what came back.
struct View {
    request_tab: usize,
    response_tab: usize,
    pretty: bool,
    sending: bool,
    response: Option<Outcome>,
}

impl View {
    fn new() -> View {
        View {
            request_tab: 0,
            response_tab: 0,
            pretty: true,
            sending: false,
            response: None,
        }
    }
}

/// Something the interface asked for, applied once the frame has been drawn: the two panes of a
/// split are drawn in one call, so they cannot write to the workspace while they read it.
enum Action {
    Open(u64),
    Close(u64),
    Toggle(u64),
    NewRequest(Option<u64>),
    NewFolder(Option<u64>),
    Delete(u64),
    Send(u64),
    ToggleSidebar,
}

pub struct Kito {
    workspace: Workspace,
    /// Folders whose children are shown.
    expanded: HashSet<u64>,
    /// The request the tree shows as picked.
    selected: Option<u64>,
    tabs: Vec<u64>,
    active: Option<u64>,
    views: HashMap<u64, View>,
    sidebar_width: f32,
    /// Whether the sidebar is showing; switching it slides it out of and back into the window.
    sidebar_open: bool,
    /// Height of the request editor above the response.
    editor_height: f32,
    sender: Sender<(u64, Outcome)>,
    receiver: Receiver<(u64, Outcome)>,
    waker: Option<Waker>,
    dirty: bool,
    saved_at: Instant,
}

impl Kito {
    pub fn new() -> Kito {
        let workspace = Workspace::load();
        let mut expanded = HashSet::new();
        expand_all(&workspace.tree, &mut expanded);

        let first = workspace
            .flattened()
            .iter()
            .find_map(|(_, node)| match node {
                Node::Request(request) => Some(request.id),
                Node::Folder(_) => None,
            });

        let mut views = HashMap::new();
        if let Some(id) = first {
            views.insert(id, View::new());
        }

        let (sender, receiver) = channel();
        Kito {
            workspace,
            expanded,
            selected: first,
            tabs: first.into_iter().collect(),
            active: first,
            views,
            sidebar_width: 272.0,
            sidebar_open: true,
            editor_height: 260.0,
            sender,
            receiver,
            waker: None,
            dirty: false,
            saved_at: Instant::now(),
        }
    }

    fn open(&mut self, id: u64) {
        if !self.tabs.contains(&id) {
            self.tabs.push(id);
        }
        self.active = Some(id);
        self.selected = Some(id);
        self.views.entry(id).or_insert_with(View::new);
    }

    fn forget(&mut self, id: u64) {
        self.tabs.retain(|tab| *tab != id);
        self.views.remove(&id);
        if self.selected == Some(id) {
            self.selected = None;
        }
        if self.active == Some(id) {
            self.active = self.tabs.last().copied();
            self.selected = self.active;
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Open(id) => self.open(id),
            Action::Close(id) => self.forget(id),
            Action::Toggle(id) => {
                if !self.expanded.remove(&id) {
                    self.expanded.insert(id);
                }
            }
            Action::NewRequest(parent) => {
                let id = self.workspace.alloc_id();
                let mut request = Request::new("Untitled request", Method::Get, String::new());
                request.id = id;
                if self.workspace.insert(parent, Node::Request(request)) {
                    self.open(id);
                    self.dirty = true;
                }
            }
            Action::NewFolder(parent) => {
                let id = self.workspace.alloc_id();
                let folder = Folder::new(id, "New folder");
                if self.workspace.insert(parent, Node::Folder(folder)) {
                    self.expanded.insert(id);
                    self.dirty = true;
                }
            }
            Action::Delete(id) => {
                if self.workspace.remove(id) {
                    self.forget(id);
                    self.dirty = true;
                }
            }
            Action::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            Action::Send(id) => {
                let Some(request) = self.workspace.request(id).cloned() else {
                    return;
                };
                if request.url.trim().is_empty() {
                    return;
                }
                if let Some(view) = self.views.get_mut(&id) {
                    view.sending = true;
                    view.response = None;
                }
                http::spawn(request, TIMEOUT, self.sender.clone(), self.waker.clone());
            }
        }
    }

    /// Writes the workspace once edits have settled, so typing does not hit the disk every frame.
    fn autosave(&mut self) {
        let settled = self.saved_at.elapsed() > Duration::from_millis(600);
        if self.dirty && settled {
            match self.workspace.save() {
                Ok(()) => {
                    self.dirty = false;
                    self.saved_at = Instant::now();
                }
                Err(error) => eprintln!("kito: could not save the workspace: {error}"),
            }
        }
    }
}

impl App for Kito {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut edits = false;

        {
            let Kito {
                workspace,
                expanded,
                selected,
                tabs,
                active,
                views,
                sidebar_width,
                sidebar_open,
                editor_height,
                dirty,
                ..
            } = self;

            // The open request is copied out for the frame: a split draws both of its panes in one
            // call, and they cannot both hold the workspace.
            let active_id = *active;
            let mut draft = active_id.and_then(|id| workspace.request(id).cloned());
            let mut view = active_id
                .and_then(|id| views.remove(&id))
                .unwrap_or_else(View::new);
            let snapshot: &Workspace = workspace;
            let was_dirty = *dirty;

            ui.column().w_fill().h_fill().children(|ui| {
                header(ui, snapshot, was_dirty, *sidebar_open, &mut left);
                ui.separator();
                // The sidebar slides in and out instead of appearing or disappearing: `shown` eases
                // between 0 and 1 (cpui asks for frames until it settles), and the pane and the
                // content beside it follow it, as winc's sidebar does.
                let shown = ui.animate("sidebar", if *sidebar_open { 1.0 } else { 0.0 });
                let visible = (*sidebar_width * shown).round();
                // Inside a resizable pane `ui.available_width()` reports the outer width, not the
                // pane's, so the pane width is derived from the window and the split here. SPLIT is
                // the divider the widget reserves between the panes, and it goes away with the
                // sidebar.
                let outer = ui.available_width();
                // With the sidebar gone the content would sit against the window edge, where the
                // split used to separate it; it keeps a margin of its own instead.
                let split = if visible > 0.0 { SPLIT } else { 10.0 };
                let pane = (outer - visible - split).max(0.0);
                let mut column = |ui: &mut Ui<'_>, draft: &mut Option<Request>, view: &mut View| {
                    // The pane's Ui reports the outer width, so the column is given the pane
                    // width explicitly; everything inside then fills that, not the window.
                    ui.column().w(pane).h_fill().children(|ui| {
                        content(
                            ui,
                            pane,
                            snapshot,
                            tabs,
                            active,
                            draft,
                            view,
                            editor_height,
                            &mut edits,
                            &mut right,
                        )
                    });
                };
                if visible <= 0.0 {
                    ui.column()
                        .w(outer)
                        .h_fill()
                        .pl(split)
                        .children(|ui| column(ui, &mut draft, &mut view));
                } else {
                    // The pane is what the widget hands back while the user drags the divider; the
                    // animated width goes in, and only a dragged one comes back out.
                    let mut width = visible;
                    ui.resizable(&mut width)
                        .min(SIDEBAR_MIN * shown)
                        .max(SIDEBAR_MAX)
                        .first(|ui| {
                            // Laid out at the width the sidebar has when fully open and shifted
                            // left as it closes, so it leaves the window rather than being
                            // squeezed; the pane clips what is left of it.
                            let slide = -(*sidebar_width - visible);
                            ui.column()
                                .w(*sidebar_width)
                                .h_fill()
                                .translate(slide, 0.0)
                                .children(|ui| tree(ui, snapshot, expanded, selected, &mut left))
                        })
                        .second(|ui| column(ui, &mut draft, &mut view));
                    if shown >= 1.0 && width > 0.0 {
                        *sidebar_width = width;
                    }
                }
            });

            // The edits go back into the tree, unless the tab changed under them.
            if let Some(draft) = draft {
                if active_id == Some(draft.id) {
                    if let Some(target) = workspace.request_mut(draft.id) {
                        *target = draft;
                    }
                }
            }
            if let Some(id) = *active {
                views.insert(id, view);
            }
            *dirty = was_dirty || edits;
        }

        for action in left.into_iter().chain(right) {
            self.apply(action);
        }
        self.autosave();
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.waker = Some(app.waker());
        for (id, outcome) in self.receiver.try_iter() {
            if let Some(view) = self.views.get_mut(&id) {
                view.sending = false;
                view.response = Some(outcome);
            }
        }
    }

    fn close_requested(&mut self, _window: cpui::Window) -> bool {
        if self.dirty {
            let _ = self.workspace.save();
            self.dirty = false;
        }
        true
    }
}

/// The title row: the window's own buttons end at [`WINDOW_BUTTONS`], the sidebar switch sits
/// right after them on the same line (winc's `first_button_x` does the same with the traffic
/// lights), then the project and its state. The empty part of the row drags the window.
fn header(
    ui: &mut Ui<'_>,
    workspace: &Workspace,
    dirty: bool,
    open: bool,
    actions: &mut Vec<Action>,
) {
    let theme = ui.theme();
    let (icon, tip) = if open {
        (IconName::Sidebar, "Hide sidebar")
    } else {
        (IconName::SidebarCollapsed, "Show sidebar")
    };
    ui.row()
        .w_fill()
        .h(TITLE_ROW)
        .pl(WINDOW_BUTTONS + 8.0)
        .pr(14)
        .gap(8)
        .items_center()
        .drag_window()
        .children(|ui| {
            if ui
                .button("")
                .icon(icon)
                .ghost()
                .small()
                .icon_only()
                .tooltip(tip)
                .clicked()
            {
                actions.push(Action::ToggleSidebar);
            }
            ui.text("kito").text_size(14.0).font_bold();
            ui.spacer();
            ui.text(format!("{} requests", workspace.request_count()))
                .text_sm()
                .muted();
            if dirty {
                ui.text("Unsaved")
                    .text_sm()
                    .text_color(theme.muted_foreground);
            } else {
                ui.text("Saved").text_sm().muted();
            }
        });
}

fn tree(
    ui: &mut Ui<'_>,
    workspace: &Workspace,
    expanded: &mut HashSet<u64>,
    selected: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    let before = *selected;
    let theme = ui.theme();

    ui.column().w_fill().h_fill().py(6).children(|ui| {
        ui.row()
            .w_fill()
            .px(10)
            .pb(6)
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.text(workspace.name.as_str()).font_semibold().truncate();
                ui.row().gap(2).children(|ui| {
                    if ui
                        .button("")
                        .icon(IconName::FolderPlus)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("New folder")
                        .clicked()
                    {
                        actions.push(Action::NewFolder(None));
                    }
                    if ui
                        .button("")
                        .icon(IconName::FilePlus)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("New request")
                        .clicked()
                    {
                        actions.push(Action::NewRequest(None));
                    }
                });
            });

        ui.scroll().w_fill().h_fill().children(|ui| {
            // Every folder's fold is eased here, at one stable place in the interface, so a fold
            // keeps its progress while the rows it hides come and go.
            let mut turns = HashMap::new();
            fold_turns(ui, &workspace.tree, expanded, &mut turns);
            let row = ui.theme().row_height + 1.0;
            ui.column().w_fill().gap(1).children(|ui| {
                nodes(
                    ui,
                    &workspace.tree,
                    0,
                    expanded,
                    &turns,
                    row,
                    selected,
                    actions,
                );
            });
        });

        // The footer winc puts a collapsed section in: here, where the tree is kept.
        ui.separator();
        ui.row()
            .w_fill()
            .px(10)
            .py(5)
            .gap(7)
            .items_center()
            .children(|ui| {
                ui.icon(IconName::TableOfContents)
                    .text_color(theme.muted_foreground)
                    .tooltip(Workspace::path().display().to_string());
                ui.text("workspace.json").text_sm().muted().truncate();
            });
    });

    // A folder is a twisty, not a selection: clicking one opens or closes it and leaves the open
    // request alone.
    if let Some(id) = *selected {
        if Some(id) != before {
            if workspace.is_folder(id) {
                actions.push(Action::Toggle(id));
                *selected = before;
            } else {
                actions.push(Action::Open(id));
            }
        }
    }
}

/// Eases each folder between closed (0) and open (1) and collects the progress by folder id.
fn fold_turns(
    ui: &mut Ui<'_>,
    entries: &[Node],
    expanded: &HashSet<u64>,
    turns: &mut HashMap<u64, f32>,
) {
    for node in entries {
        if let Node::Folder(folder) = node {
            let open = expanded.contains(&folder.id);
            let turn = ui.animate(("fold", folder.id), if open { 1.0 } else { 0.0 });
            turns.insert(folder.id, turn);
            if open {
                fold_turns(ui, &folder.children, expanded, turns);
            }
        }
    }
}

/// Height a folder's children take once it is open: every row they show, each one row tall.
fn fold_height(entries: &[Node], expanded: &HashSet<u64>, row: f32) -> f32 {
    entries
        .iter()
        .map(|node| match node {
            Node::Folder(folder) if expanded.contains(&folder.id) => {
                row + fold_height(&folder.children, expanded, row)
            }
            _ => row,
        })
        .sum()
}

#[allow(clippy::too_many_arguments)]
fn nodes(
    ui: &mut Ui<'_>,
    entries: &[Node],
    depth: usize,
    expanded: &mut HashSet<u64>,
    turns: &HashMap<u64, f32>,
    row: f32,
    selected: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    for node in entries {
        let turn = match node {
            Node::Folder(folder) => turns.get(&folder.id).copied().unwrap_or(0.0),
            Node::Request(_) => 0.0,
        };
        ui.row()
            .w_fill()
            .pl(8.0 + depth as f32 * INDENT)
            .children(|ui| match node {
                Node::Folder(folder) => {
                    ui.row().w_fill().gap(2).items_center().children(|ui| {
                        ui.sidebar_item(selected, Some(folder.id), &folder.name)
                            .icon(if turn >= 0.5 {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            });
                        if ui
                            .button("")
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("New request here")
                            .clicked()
                        {
                            actions.push(Action::NewRequest(Some(folder.id)));
                        }
                    });
                }
                Node::Request(request) => {
                    let icon = match request.body_kind {
                        BodyKind::Json => IconName::FileJson,
                        _ => IconName::File,
                    };
                    ui.sidebar_item(selected, Some(request.id), &request.name)
                        .icon(icon)
                        .badge(request.method.as_str());
                }
            });

        if let Node::Folder(folder) = node {
            if turn <= 0.0 {
                continue;
            }
            // While a folder opens or closes its rows are clipped to the part already revealed, so
            // the rows below it slide instead of jumping (winc's `TreeMotion::hidden`).
            if turn >= 1.0 {
                nodes(
                    ui,
                    &folder.children,
                    depth + 1,
                    expanded,
                    turns,
                    row,
                    selected,
                    actions,
                );
            } else {
                let full = fold_height(&folder.children, expanded, row);
                ui.column()
                    .w_fill()
                    .h(full * turn)
                    .gap(1)
                    .overflow_hidden()
                    .children(|ui| {
                        nodes(
                            ui,
                            &folder.children,
                            depth + 1,
                            expanded,
                            turns,
                            row,
                            selected,
                            actions,
                        );
                    });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn content(
    ui: &mut Ui<'_>,
    pane: f32,
    workspace: &Workspace,
    tabs: &[u64],
    active: &mut Option<u64>,
    draft: &mut Option<Request>,
    view: &mut View,
    editor_height: &mut f32,
    edits: &mut bool,
    actions: &mut Vec<Action>,
) {
    tab_strip(ui, workspace, tabs, active, actions);
    ui.separator();

    if draft.is_none() {
        ui.column().w_fill().h_fill().p(32).gap(10).children(|ui| {
            ui.heading("kito");
            ui.text("Open a request from the tree, or make a new one.")
                .muted();
            if ui.button("New request").primary().clicked() {
                actions.push(Action::NewRequest(None));
            }
        });
        return;
    }

    let sending = view.sending;
    let active_id = *active;

    {
        let request = draft.as_mut().expect("checked above");
        let ready = !request.url.trim().is_empty();

        // The toolbar has to survive a dragged-wide sidebar: every child gets an explicit width
        // taken from what is actually left, and below COMPACT the Send button moves to its own
        // row instead of being pushed off the edge.
        let width = pane;
        let compact = width < COMPACT;
        // The method field is as wide as its own label needs: a fixed 92 px was stealing the room
        // the URL wants, which is what left `https://httpbin.or` cut off in a narrow pane.
        let theme = ui.theme();
        let char_width = theme.font_size * 0.62;
        // The chevron and the field's own padding take about 56 px, and below 88 the label starts
        // to be elided ("G…"), so that is the floor rather than anything tighter.
        let method_width = (request.method.as_str().chars().count() as f32 * char_width * 0.72
            + 56.0)
            .clamp(88.0, 108.0);
        let send_width = 92.0;
        let gap = if compact { 6.0 } else { 8.0 };
        let inset = if compact { 16.0 } else { 24.0 };
        let mut clicked = false;
        let mut submitted = false;

        ui.row()
            .w_fill()
            .px(12)
            .py(10)
            .gap(gap)
            .items_center()
            .children(|ui| {
                *edits |= ui
                    .select(&mut request.method, &METHODS)
                    .w(method_width)
                    .changed();
                let room = width - inset - method_width - gap;
                let url_width = if compact {
                    room.max(140.0)
                } else {
                    (room - send_width - gap).max(160.0)
                };
                let url = ui
                    .text_input(&mut request.url)
                    .placeholder("https://api.example.com/users")
                    .w(url_width)
                    .mono()
                    .response();
                *edits |= url.changed();
                submitted |= url.submitted();
                if !compact {
                    clicked |= send_button(ui, ready, sending);
                }
            });

        if compact {
            ui.row().w_fill().px(12).children(|ui| {
                ui.spacer();
                clicked |= send_button(ui, ready, sending);
            });
        }

        if (clicked || submitted) && ready && !sending {
            if let Some(id) = active_id {
                actions.push(Action::Send(id));
            }
        }

        ui.row()
            .w_fill()
            .px(12)
            .pb(6)
            .gap(8)
            .items_center()
            .children(|ui| {
                *edits |= ui
                    .text_input(&mut request.name)
                    .placeholder("Request name")
                    .small()
                    .w((width - inset - 96.0).clamp(120.0, 240.0))
                    .changed();
                ui.spacer();
                if ui
                    .button("Delete")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .clicked()
                {
                    if let Some(id) = active_id {
                        actions.push(Action::Delete(id));
                    }
                }
            });
    }

    let View {
        request_tab,
        response_tab,
        pretty,
        sending,
        response,
    } = view;

    ui.resizable(editor_height)
        .vertical()
        .min(EDITOR_MIN)
        .max(EDITOR_MAX)
        .first(|ui| {
            let request = draft.as_mut().expect("checked above");
            editor(ui, pane, request, request_tab, edits);
        })
        .second(|ui| response_view(ui, response, *sending, response_tab, pretty));
}

/// The Send button, with the spinner that shows while a request is out.
fn send_button(ui: &mut Ui<'_>, ready: bool, sending: bool) -> bool {
    let clicked = ui
        .button("Send")
        .primary()
        .icon(IconName::Send)
        .disabled(!ready || sending)
        .response()
        .clicked();
    if sending {
        ui.spinner();
    }
    clicked
}

fn tab_strip(
    ui: &mut Ui<'_>,
    workspace: &Workspace,
    tabs: &[u64],
    active: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    let mut open = None;
    ui.row()
        .w_fill()
        .h(40)
        .px(8)
        .gap(2)
        .items_center()
        .children(|ui| {
            for &id in tabs.iter() {
                let Some(request) = workspace.request(id) else {
                    continue;
                };
                let current = *active == Some(id);
                ui.row().gap(4).items_center().children(|ui| {
                    ui.text(request.method.as_str())
                        .text_sm()
                        .font_semibold()
                        .text_color(method_color(request.method));
                    let icon = match request.body_kind {
                        BodyKind::Json => IconName::FileJson,
                        _ => IconName::File,
                    };
                    let clicked = if current {
                        ui.button(request.name.as_str())
                            .icon(icon)
                            .small()
                            .response()
                            .clicked()
                    } else {
                        ui.button(request.name.as_str())
                            .icon(icon)
                            .ghost()
                            .small()
                            .response()
                            .clicked()
                    };
                    if clicked && !current {
                        open = Some(id);
                    }
                    if ui.button("✕").ghost().small().clicked() {
                        actions.push(Action::Close(id));
                    }
                });
            }

            if ui
                .button("+")
                .ghost()
                .small()
                .tooltip("New request")
                .clicked()
            {
                actions.push(Action::NewRequest(None));
            }
        });

    if let Some(id) = open {
        *active = Some(id);
        actions.push(Action::Open(id));
    }
}

fn editor(ui: &mut Ui<'_>, pane: f32, request: &mut Request, tab: &mut usize, edits: &mut bool) {
    ui.row().w_fill().px(12).children(|ui| {
        *edits |= ui.tabs(tab, &REQUEST_TABS).changed();
    });

    ui.column()
        .w_fill()
        .h_fill()
        .px(12)
        .py(8)
        .children(|ui| match *tab {
            0 => *edits |= rows_editor(ui, pane, &mut request.params, "No query parameters."),
            1 => *edits |= rows_editor(ui, pane, &mut request.headers, "No headers."),
            _ => *edits |= body_editor(ui, request),
        });
}

fn response_view(
    ui: &mut Ui<'_>,
    response: &mut Option<Outcome>,
    sending: bool,
    tab: &mut usize,
    pretty: &mut bool,
) {
    let theme = ui.theme();

    ui.column().w_fill().h_fill().children(|ui| {
        ui.row()
            .w_fill()
            .px(12)
            .py(8)
            .gap(12)
            .items_center()
            .children(|ui| {
                if sending {
                    ui.spinner();
                    ui.text("Sending…").text_sm().muted();
                    return;
                }
                match response.as_ref() {
                    None => {
                        ui.text("No response yet").text_sm().muted();
                    }
                    Some(outcome) => {
                        ui.text(outcome.status_text())
                            .text_sm()
                            .font_semibold()
                            .text_color(status_color(outcome.status, &theme));
                        ui.text(format!("{} ms", outcome.elapsed.as_millis()))
                            .text_sm()
                            .muted();
                        ui.text(size_text(outcome.size)).text_sm().muted();
                        if outcome.json.is_some() {
                            ui.spacer();
                            ui.checkbox(pretty, "Pretty");
                        }
                    }
                }
            });

        if sending {
            return;
        }
        let Some(outcome) = response.as_ref() else {
            return;
        };

        if let Some(error) = &outcome.error {
            ui.column().w_fill().px(12).py(8).gap(4).children(|ui| {
                ui.text(outcome.url.as_str())
                    .text_sm()
                    .mono()
                    .muted()
                    .selectable();
                ui.text(error).text_sm().text_color(theme.danger);
            });
            return;
        }

        ui.row().w_fill().px(12).children(|ui| {
            ui.tabs(tab, &RESPONSE_TABS);
        });

        ui.scroll()
            .w_fill()
            .h_fill()
            .px(12)
            .py(6)
            .children(|ui| match *tab {
                0 => {
                    ui.text(outcome.view(*pretty))
                        .mono()
                        .text_sm()
                        .selectable()
                        .w_fill();
                }
                _ => {
                    ui.column().w_fill().gap(4).children(|ui| {
                        let name_width = (ui.available_width() * 0.35).clamp(80.0, 220.0);
                        for (name, value) in &outcome.headers {
                            ui.row().w_fill().gap(12).children(|ui| {
                                ui.text(name).mono().text_sm().muted().w(name_width);
                                ui.text(value).mono().text_sm().selectable().w_fill();
                            });
                        }
                    });
                }
            });
    });
}

/// The name/value table under Params and Headers. Returns whether anything changed.
#[allow(clippy::ptr_arg)] // the Add button pushes and the ✕ removes, so the vector itself is used
fn rows_editor(ui: &mut Ui<'_>, pane: f32, rows: &mut Vec<Param>, empty_hint: &str) -> bool {
    let mut changed = false;
    let mut remove = None;

    ui.column().w_fill().gap(6).children(|ui| {
        if rows.is_empty() {
            ui.text(empty_hint).text_sm().muted();
        }
        for (index, row) in rows.iter_mut().enumerate() {
            // Explicit widths from what is left: a row of w_fill children overflows the pane once
            // the sidebar is dragged wide, which is how the value field used to escape the window.
            let width = pane;
            let name_width = (width * 0.32).clamp(90.0, 200.0);
            let value_width = (width - name_width - 96.0).max(110.0);
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                changed |= ui.checkbox(&mut row.enabled, "").changed();
                changed |= ui
                    .text_input(&mut row.name)
                    .placeholder("Name")
                    .mono()
                    .w(name_width)
                    .changed();
                changed |= ui
                    .text_input(&mut row.value)
                    .placeholder("Value")
                    .mono()
                    .w(value_width)
                    .changed();
                if ui.button("✕").ghost().small().clicked() {
                    remove = Some(index);
                }
            });
        }
        if ui
            .button("Add")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .clicked()
        {
            rows.push(Param::default());
            changed = true;
        }
    });

    if let Some(index) = remove {
        rows.remove(index);
        changed = true;
    }
    changed
}

/// The body of a request. Returns whether anything changed.
fn body_editor(ui: &mut Ui<'_>, request: &mut Request) -> bool {
    let mut changed = false;

    ui.column().w_fill().h_fill().gap(8).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("Type").text_sm().muted();
            changed |= ui
                .select(&mut request.body_kind, &BODY_KINDS)
                .w(160)
                .changed();
            ui.spacer();
            if request.body_kind == BodyKind::Json && ui.button("Format").ghost().small().clicked()
            {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&request.body) {
                    if let Ok(pretty) = serde_json::to_string_pretty(&value) {
                        request.body = pretty;
                        changed = true;
                    }
                }
            }
        });

        if request.body_kind == BodyKind::None {
            ui.text("This request sends no body.").text_sm().muted();
        } else {
            changed |= ui
                .textarea(&mut request.body)
                .mono()
                .h_fill()
                .placeholder(match request.body_kind {
                    BodyKind::Json => "{\n  \"key\": \"value\"\n}",
                    BodyKind::Form => "key=value&other=value",
                    _ => "Body",
                })
                .changed();
        }
    });

    changed
}

fn expand_all(nodes: &[Node], expanded: &mut HashSet<u64>) {
    for node in nodes {
        if let Node::Folder(folder) = node {
            expanded.insert(folder.id);
            expand_all(&folder.children, expanded);
        }
    }
}

fn method_color(method: Method) -> Color {
    match method {
        Method::Get => Color::hex(0x22c55e),
        Method::Post => Color::hex(0xeab308),
        Method::Put => Color::hex(0x3b82f6),
        Method::Patch => Color::hex(0xa855f7),
        Method::Delete => Color::hex(0xef4444),
        Method::Head | Method::Options => Color::hex(0x94a3b8),
    }
}

fn status_color(status: u16, theme: &Theme) -> Color {
    match status {
        0 => theme.danger,
        200..=299 => theme.success,
        300..=399 => theme.accent,
        400..=499 => theme.warning,
        _ => theme.danger,
    }
}

/// `1.2 kB`, with the units a person reads at a glance.
fn size_text(bytes: usize) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} kB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

#[cfg(test)]
mod tests {
    use super::size_text;

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(2048), "2.0 kB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }
}
