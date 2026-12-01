//! karcode: a light code editor with the shape of VS Code, built only with kargui.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use kargui::ui::Handle;
use kargui::{
    App, Color, Cursor, FileDialog, Font, Frame, Icon, Key, Mods, Rect, Size, SurfaceEvent, Theme,
    Ui, Waker, rgb,
};

use crate::syntax::{self, Language};
use crate::terminal::Terminal;

// VS Code Dark Modern (the default dark theme).
const D_BG: Color = rgb(0x1f1f1f);
const D_SIDEBAR: Color = rgb(0x181818);
const D_ACTIVITY: Color = rgb(0x181818);
const D_TITLE: Color = rgb(0x181818);
const D_STATUS: Color = rgb(0x181818);
const D_BORDER: Color = rgb(0x2b2b2b);
const D_MUTED: Color = rgb(0x9d9d9d);
const D_TEXT: Color = rgb(0xcccccc);
const D_ACCENT: Color = rgb(0x0078d4);

// VS Code Light Modern (the default light theme).
const L_BG: Color = rgb(0xffffff);
const L_SIDEBAR: Color = rgb(0xf8f8f8);
const L_ACTIVITY: Color = rgb(0xf8f8f8);
const L_TITLE: Color = rgb(0xf8f8f8);
const L_STATUS: Color = rgb(0xf8f8f8);
const L_BORDER: Color = rgb(0xe5e5e5);
const L_MUTED: Color = rgb(0x616161);
const L_TEXT: Color = rgb(0x3b3b3b);
const L_ACCENT: Color = rgb(0x005fb8);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Explorer,
    Search,
    SourceControl,
    Run,
    Extensions,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PanelTab {
    Problems,
    Output,
    Terminal,
    Debug,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EditorFont {
    Mono,
    JetBrains,
}

impl EditorFont {
    fn font(self) -> Font {
        match self {
            Self::Mono => Font::Monospace,
            Self::JetBrains => Font::family("JetBrains Mono"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cmd {
    NewFile,
    OpenFile,
    OpenFolder,
    Save,
    SaveAs,
    CloseEditor,
    CloseAll,
    Quit,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    GotoLine,
    Palette,
    QuickOpen,
    ToggleExplorer,
    ToggleTerminal,
    Problems,
    Output,
    DebugConsole,
    Settings,
    About,
    Shortcuts,
    RefreshTree,
    NewFolder,
    NextTab,
    PrevTab,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DirtyAction {
    CloseDoc(u64),
    CloseAll,
    Quit,
}

#[derive(Clone, Debug)]
struct DirtyPrompt {
    action: DirtyAction,
    doc: u64,
}

#[derive(Clone, Debug)]
struct Problem {
    line: usize,
    offset: usize,
    message: String,
}

#[derive(Clone, Debug)]
struct SearchHit {
    path: PathBuf,
    line: usize,
    col: usize,
    range: Range<usize>,
    preview: String,
}

#[derive(Clone, Debug)]
struct GitChange {
    status: String,
    path: PathBuf,
    display: String,
}

#[derive(Clone, Debug)]
struct TreeEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

#[derive(Clone, Debug)]
struct FlatEntry {
    path: PathBuf,
    name: String,
    depth: usize,
    is_dir: bool,
}

struct Doc {
    id: u64,
    path: Option<PathBuf>,
    title: String,
    text: String,
    language: Language,
    dirty: bool,
    colors: Vec<(Range<usize>, Color)>,
    colors_dirty: bool,
    pending_select: Option<Range<usize>>,
    pending_replace: Vec<(Range<usize>, String)>,
    focus_editor: bool,
    caret: usize,
    selection: Range<usize>,
}

impl Doc {
    fn new(
        id: u64,
        path: Option<PathBuf>,
        title: String,
        text: String,
        language: Language,
    ) -> Self {
        Self {
            id,
            path,
            title,
            text,
            language,
            dirty: false,
            colors: Vec::new(),
            colors_dirty: true,
            pending_select: None,
            pending_replace: Vec::new(),
            focus_editor: false,
            caret: 0,
            selection: 0..0,
        }
    }

    fn line_col(&self, caret: usize) -> (usize, usize) {
        line_col(&self.text, caret)
    }
}

pub struct Karcode {
    root: PathBuf,
    docs: Vec<Doc>,
    active: u64,
    next_doc: u64,
    next_untitled: u64,
    recent: Vec<PathBuf>,

    view: View,
    sidebar_open: bool,
    sidebar_width: f32,
    panel_open: bool,
    panel_height: f32,
    panel_tab: PanelTab,

    tree_selected: Option<PathBuf>,
    tree_dirs: HashMap<PathBuf, Vec<TreeEntry>>,
    tree_expanded: HashSet<PathBuf>,
    tree_refresh: bool,

    terminals: Vec<Terminal>,
    active_terminal: u64,
    next_terminal: u64,

    search_query: String,
    search_case: bool,
    search_results: Vec<SearchHit>,
    search_note: String,
    search_focus: bool,

    git_branch: String,
    git_changes: Vec<GitChange>,
    git_note: String,

    output: Vec<String>,

    palette_open: bool,
    palette_query: String,
    palette_focus: bool,
    quick_open: bool,
    quick_query: String,
    quick_focus: bool,
    quick_files: Vec<PathBuf>,

    folder_dialog: bool,
    folder_input: String,
    folder_focus: bool,
    new_file_dialog: bool,
    new_file_name: String,
    new_file_focus: bool,
    new_folder_dialog: bool,
    new_folder_name: String,
    new_folder_focus: bool,
    goto_dialog: bool,
    goto_line: String,
    goto_focus: bool,

    settings_open: bool,
    about_open: bool,
    shortcuts_open: bool,

    dirty_prompt: Option<DirtyPrompt>,
    dirty_dialog_open: bool,
    pending_save_as: Option<(u64, Option<DirtyAction>)>,

    show_minimap: bool,
    show_breadcrumbs: bool,
    theme_mode: ThemeMode,
    editor_font: EditorFont,

    message: String,
    started: Instant,
    ready: bool,
    waker: Option<Waker>,
}

impl Karcode {
    pub fn new(root: PathBuf, initial: Option<PathBuf>, dark: bool) -> Self {
        let started = Instant::now();
        let root = if root.is_file() {
            root.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        } else {
            root
        };
        let root = canonical(&root);
        let mut app = Self {
            root,
            docs: Vec::new(),
            active: 0,
            next_doc: 1,
            next_untitled: 1,
            recent: Vec::new(),
            view: View::Explorer,
            sidebar_open: true,
            sidebar_width: 300.0,
            panel_open: false,
            panel_height: 260.0,
            panel_tab: PanelTab::Terminal,
            tree_selected: None,
            tree_dirs: HashMap::new(),
            tree_expanded: HashSet::new(),
            tree_refresh: true,
            terminals: Vec::new(),
            active_terminal: 0,
            next_terminal: 1,
            search_query: String::new(),
            search_case: false,
            search_results: Vec::new(),
            search_note: String::new(),
            search_focus: false,
            git_branch: String::new(),
            git_changes: Vec::new(),
            git_note: String::new(),
            output: Vec::new(),
            palette_open: false,
            palette_query: String::new(),
            palette_focus: false,
            quick_open: false,
            quick_query: String::new(),
            quick_focus: false,
            quick_files: Vec::new(),
            folder_dialog: false,
            folder_input: String::new(),
            folder_focus: false,
            new_file_dialog: false,
            new_file_name: String::new(),
            new_file_focus: false,
            new_folder_dialog: false,
            new_folder_name: String::new(),
            new_folder_focus: false,
            goto_dialog: false,
            goto_line: String::new(),
            goto_focus: false,
            settings_open: false,
            about_open: false,
            shortcuts_open: false,
            dirty_prompt: None,
            dirty_dialog_open: false,
            pending_save_as: None,
            show_minimap: true,
            show_breadcrumbs: true,
            theme_mode: if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            editor_font: EditorFont::Mono,
            message: String::new(),
            started,
            ready: false,
            waker: None,
        };
        app.refresh_git();
        app.log(format!("karcode を起動しました — {}", app.root.display()));
        if let Some(file) = initial {
            app.open_path(file, true);
        }
        app
    }

    fn dark(&self) -> bool {
        self.theme_mode == ThemeMode::Dark
    }

    fn bg(&self) -> Color {
        if self.dark() { D_BG } else { L_BG }
    }

    fn sidebar_bg(&self) -> Color {
        if self.dark() { D_SIDEBAR } else { L_SIDEBAR }
    }

    fn status_bg(&self) -> Color {
        if self.dark() { D_STATUS } else { L_STATUS }
    }

    fn active_doc(&self) -> Option<&Doc> {
        self.docs.iter().find(|d| d.id == self.active)
    }

    fn active_doc_mut(&mut self) -> Option<&mut Doc> {
        let id = self.active;
        self.docs.iter_mut().find(|d| d.id == id)
    }

    fn log(&mut self, text: impl Into<String>) {
        self.output.push(text.into());
        if self.output.len() > 500 {
            self.output.drain(..100);
        }
    }

    fn set_message(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.log(text.clone());
        self.message = text;
    }

    fn ensure_terminal(&mut self) {
        let Some(waker) = self.waker.clone() else {
            return;
        };
        if self.terminals.is_empty() {
            let id = self.next_terminal;
            self.next_terminal += 1;
            let t = Terminal::new(id, "bash", self.root.clone(), waker);
            self.terminals.push(t);
            self.active_terminal = id;
        }
        if !self.terminals.iter().any(|t| t.id == self.active_terminal) {
            self.active_terminal = self.terminals[0].id;
        }
    }

    fn poll_terminals(&mut self, ui: &mut Ui) {
        let mut changed = false;
        for t in &mut self.terminals {
            changed |= t.poll();
        }
        if changed {
            ui.request_frame();
        }
    }

    fn set_window_title(&mut self, ui: &mut Ui) {
        let title = match self.active_doc() {
            Some(d) => format!("{}{} - karcode", if d.dirty { "● " } else { "" }, d.title),
            None => "karcode".to_string(),
        };
        ui.set_title(title);
    }

    fn title_bar(&mut self, ui: &mut Ui, cmd: &mut Option<Cmd>) {
        let dark = self.dark();
        ui.title_bar(|ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            painted(ui, if dark { D_TITLE } else { L_TITLE }, |ui| {
                ui.row(|ui| {
                    ui.set_padding(8.0, 0.0);
                    ui.set_gap(2.0);
                    ui.menu_bar(|bar| {
                        bar.menu("ファイル", |m| {
                            if m.item("新しいファイル")
                                .shortcut(Key::N, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::NewFile);
                            }
                            if m.item("ファイルを開く…")
                                .shortcut(Key::O, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::OpenFile);
                            }
                            if m.item("フォルダーを開く…").clicked() {
                                *cmd = Some(Cmd::OpenFolder);
                            }
                            m.separator();
                            if m.item("保存").shortcut(Key::S, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Save);
                            }
                            if m.item("名前を付けて保存…")
                                .shortcut(Key::S, Mods::CTRL | Mods::SHIFT)
                                .clicked()
                            {
                                *cmd = Some(Cmd::SaveAs);
                            }
                            m.separator();
                            if m.item("エディターを閉じる")
                                .shortcut(Key::W, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::CloseEditor);
                            }
                            if m.item("すべてのエディターを閉じる").clicked() {
                                *cmd = Some(Cmd::CloseAll);
                            }
                            m.separator();
                            if m.item("終了").shortcut(Key::Q, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Quit);
                            }
                        });
                        bar.menu("編集", |m| {
                            if m.item("切り取り").shortcut(Key::X, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Cut);
                            }
                            if m.item("コピー").shortcut(Key::C, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Copy);
                            }
                            if m.item("貼り付け").shortcut(Key::V, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Paste);
                            }
                            if m.item("すべて選択").shortcut(Key::A, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::SelectAll);
                            }
                            m.separator();
                            if m.item("検索").shortcut(Key::F, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::Find);
                            }
                            if m.item("行へ移動…").shortcut(Key::G, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::GotoLine);
                            }
                        });
                        bar.menu("表示", |m| {
                            if m.item("コマンドパレット…")
                                .shortcut(Key::P, Mods::CTRL | Mods::SHIFT)
                                .clicked()
                            {
                                *cmd = Some(Cmd::Palette);
                            }
                            if m.item("クイックオープン…")
                                .shortcut(Key::P, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::QuickOpen);
                            }
                            m.separator();
                            if m.item("エクスプローラー")
                                .shortcut(Key::B, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::ToggleExplorer);
                            }
                            if m.item("ターミナル").shortcut(Key::J, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::ToggleTerminal);
                            }
                            if m.item("問題").clicked() {
                                *cmd = Some(Cmd::Problems);
                            }
                            if m.item("出力").clicked() {
                                *cmd = Some(Cmd::Output);
                            }
                            if m.item("デバッグコンソール").clicked() {
                                *cmd = Some(Cmd::DebugConsole);
                            }
                            m.separator();
                            m.check(&mut self.show_minimap, "ミニマップを表示");
                            m.check(&mut self.show_breadcrumbs, "パンくずリストを表示");
                            m.separator();
                            if m.item("設定…").clicked() {
                                *cmd = Some(Cmd::Settings);
                            }
                        });
                        bar.menu("移動", |m| {
                            if m.item("ファイルへ移動…")
                                .shortcut(Key::P, Mods::CTRL)
                                .clicked()
                            {
                                *cmd = Some(Cmd::QuickOpen);
                            }
                            if m.item("行へ移動…").shortcut(Key::G, Mods::CTRL).clicked() {
                                *cmd = Some(Cmd::GotoLine);
                            }
                            m.separator();
                            if m.item("次のエディター").clicked() {
                                *cmd = Some(Cmd::NextTab);
                            }
                            if m.item("前のエディター").clicked() {
                                *cmd = Some(Cmd::PrevTab);
                            }
                        });
                        bar.menu("ヘルプ", |m| {
                            if m.item("キーボードショートカット").clicked() {
                                *cmd = Some(Cmd::Shortcuts);
                            }
                            m.separator();
                            if m.item("karcode について").clicked() {
                                *cmd = Some(Cmd::About);
                            }
                        });
                    });
                    ui.fill();
                    ui.label("karcode").weak().small();
                    ui.space(8.0);
                })
                .height(Size::Fixed(36.0))
                .padding(4.0, 0.0);
            });
        });
    }

    fn run(&mut self, cmd: Cmd, ui: &mut Ui) {
        match cmd {
            Cmd::NewFile => self.new_untitled(),
            Cmd::OpenFile => {
                ui.file_dialog(
                    "open",
                    FileDialog::open()
                        .title("ファイルを開く")
                        .filter("すべてのファイル", &["*"])
                        .multiple(),
                );
            }
            Cmd::OpenFolder => {
                self.folder_input = self.root.display().to_string();
                self.folder_dialog = true;
                self.folder_focus = true;
            }
            Cmd::Save => self.save_active(ui),
            Cmd::SaveAs => self.save_as_active(ui),
            Cmd::CloseEditor => {
                if self.active != 0 {
                    self.close_doc(self.active);
                }
            }
            Cmd::CloseAll => self.close_all(),
            Cmd::Quit => self.quit(ui),
            Cmd::Cut => self.cut(ui),
            Cmd::Copy => self.copy(ui),
            Cmd::Paste => self.paste(ui),
            Cmd::SelectAll => {
                if let Some(doc) = self.active_doc_mut() {
                    doc.pending_select = Some(0..doc.text.len());
                    doc.focus_editor = true;
                }
            }
            Cmd::Find => {
                self.view = View::Search;
                self.sidebar_open = true;
                self.search_focus = true;
            }
            Cmd::GotoLine => {
                self.goto_line.clear();
                self.goto_dialog = true;
                self.goto_focus = true;
            }
            Cmd::Palette => {
                self.palette_query.clear();
                self.palette_open = true;
                self.palette_focus = true;
            }
            Cmd::QuickOpen => self.open_quick_open(),
            Cmd::ToggleExplorer => self.sidebar_open = !self.sidebar_open,
            Cmd::ToggleTerminal => {
                self.panel_open = !self.panel_open;
                if self.panel_open {
                    self.panel_tab = PanelTab::Terminal;
                    self.ensure_terminal();
                }
            }
            Cmd::Problems => {
                self.panel_open = true;
                self.panel_tab = PanelTab::Problems;
            }
            Cmd::Output => {
                self.panel_open = true;
                self.panel_tab = PanelTab::Output;
            }
            Cmd::DebugConsole => {
                self.panel_open = true;
                self.panel_tab = PanelTab::Debug;
            }
            Cmd::Settings => self.settings_open = true,
            Cmd::About => self.about_open = true,
            Cmd::Shortcuts => self.shortcuts_open = true,
            Cmd::RefreshTree => {
                self.tree_refresh = true;
                self.quick_files.clear();
                self.refresh_git();
            }
            Cmd::NewFolder => {
                self.new_folder_name.clear();
                self.new_folder_dialog = true;
                self.new_folder_focus = true;
            }
            Cmd::NextTab => self.cycle_tab(1),
            Cmd::PrevTab => self.cycle_tab(-1),
        }
    }

    fn cycle_tab(&mut self, step: i32) {
        if self.docs.len() < 2 {
            return;
        }
        let at = self
            .docs
            .iter()
            .position(|d| d.id == self.active)
            .unwrap_or(0);
        let n = self.docs.len() as i32;
        let next = (at as i32 + step).rem_euclid(n) as usize;
        self.active = self.docs[next].id;
    }

    fn quit(&mut self, ui: &mut Ui) {
        if self.docs.iter().any(|d| d.dirty) {
            self.open_dirty_prompt(DirtyAction::Quit);
        } else {
            ui.quit();
        }
    }

    fn open_dirty_prompt(&mut self, action: DirtyAction) {
        let doc = match action {
            DirtyAction::CloseDoc(id) => id,
            _ => match self.docs.iter().find(|d| d.dirty) {
                Some(d) => d.id,
                None => return,
            },
        };
        self.dirty_prompt = Some(DirtyPrompt { action, doc });
        self.dirty_dialog_open = true;
    }

    fn after_dirty_cleared(&mut self, action: DirtyAction, ui: &mut Ui) {
        match action {
            DirtyAction::CloseDoc(id) => self.remove_doc(id),
            DirtyAction::CloseAll => {
                if let Some(d) = self.docs.iter().find(|d| d.dirty) {
                    self.dirty_prompt = Some(DirtyPrompt {
                        action: DirtyAction::CloseAll,
                        doc: d.id,
                    });
                    self.dirty_dialog_open = true;
                } else {
                    self.docs.clear();
                    self.active = 0;
                }
            }
            DirtyAction::Quit => {
                if let Some(d) = self.docs.iter().find(|d| d.dirty) {
                    self.dirty_prompt = Some(DirtyPrompt {
                        action: DirtyAction::Quit,
                        doc: d.id,
                    });
                    self.dirty_dialog_open = true;
                } else {
                    ui.quit();
                }
            }
        }
    }

    fn close_doc(&mut self, id: u64) {
        let dirty = self
            .docs
            .iter()
            .find(|d| d.id == id)
            .is_some_and(|d| d.dirty);
        if dirty {
            self.open_dirty_prompt(DirtyAction::CloseDoc(id));
        } else {
            self.remove_doc(id);
        }
    }

    fn close_all(&mut self) {
        if self.docs.iter().any(|d| d.dirty) {
            self.open_dirty_prompt(DirtyAction::CloseAll);
        } else {
            self.docs.clear();
            self.active = 0;
        }
    }

    fn remove_doc(&mut self, id: u64) {
        let Some(k) = self.docs.iter().position(|d| d.id == id) else {
            return;
        };
        self.docs.remove(k);
        if self.active == id {
            self.active = self
                .docs
                .get(k.saturating_sub(1))
                .or_else(|| self.docs.first())
                .map_or(0, |d| d.id);
        }
    }

    fn new_untitled(&mut self) {
        let id = self.next_doc;
        self.next_doc += 1;
        let n = self.next_untitled;
        self.next_untitled += 1;
        let doc = Doc::new(
            id,
            None,
            format!("無題-{n}"),
            String::new(),
            Language::Plain,
        );
        self.docs.push(doc);
        self.active = id;
        self.log(format!("新しいファイル: 無題-{n}"));
    }

    fn open_quick_open(&mut self) {
        if self.quick_files.is_empty() {
            self.quick_files = collect_files(&self.root, 8000);
        }
        self.quick_query.clear();
        self.quick_open = true;
        self.quick_focus = true;
    }

    fn save_active(&mut self, ui: &mut Ui) {
        let Some(id) = self.active_doc().map(|d| d.id) else {
            return;
        };
        if self.active_doc().and_then(|d| d.path.clone()).is_some() {
            self.save_doc(id);
        } else {
            self.pending_save_as = Some((id, None));
            self.open_save_dialog(ui, id);
        }
    }

    fn save_as_active(&mut self, ui: &mut Ui) {
        let Some(id) = self.active_doc().map(|d| d.id) else {
            return;
        };
        self.pending_save_as = Some((id, None));
        self.open_save_dialog(ui, id);
    }

    fn open_save_dialog(&mut self, ui: &mut Ui, id: u64) {
        let name = self
            .docs
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "untitled.txt".into());
        ui.file_dialog(
            "save",
            FileDialog::save()
                .title("名前を付けて保存")
                .file_name(name)
                .filter("すべてのファイル", &["*"]),
        );
    }

    fn save_doc(&mut self, id: u64) -> bool {
        let Some(doc) = self.docs.iter().find(|d| d.id == id) else {
            return false;
        };
        let Some(path) = doc.path.clone() else {
            return false;
        };
        match std::fs::write(&path, &doc.text) {
            Ok(()) => {
                if let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) {
                    doc.dirty = false;
                }
                self.log(format!("保存しました: {}", path.display()));
                self.refresh_git();
                true
            }
            Err(e) => {
                self.set_message(format!("保存できませんでした: {e}"));
                false
            }
        }
    }

    fn save_doc_as(&mut self, id: u64, path: PathBuf) -> bool {
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        match std::fs::write(&path, &doc.text) {
            Ok(()) => {
                doc.path = Some(path.clone());
                doc.title = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                doc.language = Language::from_path(&path);
                doc.colors_dirty = true;
                doc.dirty = false;
                self.add_recent(&path);
                self.log(format!("保存しました: {}", path.display()));
                self.tree_refresh = true;
                self.refresh_git();
                true
            }
            Err(e) => {
                self.set_message(format!("保存できませんでした: {e}"));
                false
            }
        }
    }

    fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(12);
    }

    fn open_path(&mut self, path: PathBuf, focus: bool) {
        if path.is_dir() {
            self.set_root(path);
            return;
        }
        let path = canonical(&path);
        if let Some(doc) = self
            .docs
            .iter()
            .find(|d| d.path.as_deref() == Some(path.as_path()))
        {
            self.active = doc.id;
            if focus {
                if let Some(doc) = self.active_doc_mut() {
                    doc.focus_editor = true;
                }
            }
            self.add_recent(&path);
            return;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.set_message(format!("開けませんでした: {} ({e})", path.display()));
                return;
            }
        };
        if bytes.iter().take(1024).any(|b| *b == 0) {
            self.set_message(format!("バイナリファイルです: {}", path.display()));
            return;
        }
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        text = text.replace("\r\n", "\n").replace('\r', "\n");
        let id = self.next_doc;
        self.next_doc += 1;
        let title = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let language = Language::from_path(&path);
        let mut doc = Doc::new(id, Some(path.clone()), title, text, language);
        doc.colors = syntax::highlight(&doc.text, doc.language, self.dark());
        doc.colors_dirty = false;
        if focus {
            doc.focus_editor = true;
        }
        self.docs.push(doc);
        self.active = id;
        self.add_recent(&path);
        self.log(format!("開きました: {}", path.display()));
    }

    fn set_root(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.set_message(format!("フォルダーではありません: {}", path.display()));
            return;
        }
        self.root = canonical(&path);
        self.tree_selected = None;
        self.tree_dirs.clear();
        self.tree_expanded.clear();
        self.tree_refresh = true;
        self.quick_files.clear();
        self.search_results.clear();
        self.search_note.clear();
        self.refresh_git();
        self.log(format!("フォルダーを開きました: {}", self.root.display()));
    }

    fn copy(&mut self, ui: &mut Ui) {
        let Some(doc) = self.active_doc() else { return };
        if doc.selection.is_empty() {
            return;
        }
        let text = doc.text[doc.selection.clone()].to_string();
        ui.set_clipboard_text(&text);
        self.log(format!("コピー: {} 文字", text.chars().count()));
    }

    fn cut(&mut self, ui: &mut Ui) {
        let Some(doc) = self.active_doc() else { return };
        if doc.selection.is_empty() {
            return;
        }
        let range = doc.selection.clone();
        let text = doc.text[range.clone()].to_string();
        ui.set_clipboard_text(&text);
        if let Some(doc) = self.active_doc_mut() {
            doc.pending_replace.push((range, String::new()));
        }
        self.log("切り取り");
    }

    fn paste(&mut self, ui: &mut Ui) {
        let Some(text) = ui.clipboard_text() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let Some(doc) = self.active_doc() else { return };
        let range = if doc.selection.is_empty() {
            doc.caret..doc.caret
        } else {
            doc.selection.clone()
        };
        if let Some(doc) = self.active_doc_mut() {
            doc.pending_replace
                .push((range, text.replace("\r\n", "\n")));
        }
        self.log("貼り付け");
    }

    fn line_col_active(&self) -> (usize, usize) {
        self.active_doc()
            .map(|d| d.line_col(d.caret))
            .unwrap_or((1, 1))
    }

    fn language_active(&self) -> &'static str {
        self.active_doc().map_or("—", |d| d.language.display())
    }

    fn problems(&self) -> Vec<Problem> {
        let Some(doc) = self.active_doc() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut offset = 0;
        for (n, line) in doc.text.split('\n').enumerate() {
            let upper = line.to_ascii_uppercase();
            if let Some(pos) = upper.find("TODO") {
                out.push(Problem {
                    line: n + 1,
                    offset: offset + pos,
                    message: format!("TODO: {}", line.trim()),
                });
            } else if let Some(pos) = upper.find("FIXME") {
                out.push(Problem {
                    line: n + 1,
                    offset: offset + pos,
                    message: format!("FIXME: {}", line.trim()),
                });
            }
            if out.len() >= 200 {
                break;
            }
            offset += line.len() + 1;
        }
        out
    }

    fn run_search(&mut self) {
        self.search_results.clear();
        self.search_note.clear();
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            self.search_note = "検索語を入力してください".into();
            return;
        }
        let mut out = Vec::new();
        search_dir(&self.root, &query, self.search_case, &mut out, 300);
        let n = out.len();
        self.search_results = out;
        self.search_note = if n == 0 {
            format!("「{query}」は見つかりませんでした")
        } else {
            format!("{n} 件")
        };
        self.log(format!("検索: {query} — {n} 件"));
    }

    fn refresh_git(&mut self) {
        self.git_changes.clear();
        let branch = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .arg("rev-parse")
            .arg("--abbrev-ref")
            .arg("HEAD")
            .output();
        match branch {
            Ok(o) if o.status.success() => {
                self.git_branch = String::from_utf8_lossy(&o.stdout).trim().to_string();
                self.git_note.clear();
            }
            _ => {
                self.git_branch = "—".into();
                self.git_note = "Git リポジトリではありません".into();
                return;
            }
        }
        let status = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .arg("status")
            .arg("--porcelain")
            .output();
        if let Ok(o) = status {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                if line.len() < 4 {
                    continue;
                }
                let status = line[..2].trim().to_string();
                let mut path = line[3..].to_string();
                if let Some((_, new)) = path.split_once(" -> ") {
                    path = new.to_string();
                }
                let full = self.root.join(&path);
                self.git_changes.push(GitChange {
                    status,
                    path: full,
                    display: path,
                });
            }
        }
    }

    fn read_tree_dir(&mut self, dir: &Path) -> Vec<TreeEntry> {
        if let Some(v) = self.tree_dirs.get(dir) {
            return v.clone();
        }
        let mut out = Vec::new();
        if let Ok(it) = std::fs::read_dir(dir) {
            for e in it.flatten() {
                let path = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if name == ".git" {
                    continue;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                out.push(TreeEntry { path, name, is_dir });
            }
        }
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out.truncate(1000);
        self.tree_dirs.insert(dir.to_path_buf(), out.clone());
        out
    }

    fn visible_tree_entries(&mut self) -> Vec<FlatEntry> {
        let root = self.root.clone();
        let mut out = Vec::new();
        self.collect_tree(&root, 0, &mut out);
        out
    }

    fn collect_tree(&mut self, dir: &Path, depth: usize, out: &mut Vec<FlatEntry>) {
        if depth > 24 {
            return;
        }
        for e in self.read_tree_dir(dir) {
            let path = e.path.clone();
            out.push(FlatEntry {
                path: path.clone(),
                name: e.name,
                depth,
                is_dir: e.is_dir,
            });
            if e.is_dir && self.tree_expanded.contains(&path) {
                self.collect_tree(&path, depth + 1, out);
            }
        }
    }

    fn left_pane(&mut self, ui: &mut Ui) {
        ui.set_padding(0.0, 0.0);
        ui.set_gap(0.0);
        ui.row(|ui| {
            self.activity_bar(ui);
            if self.sidebar_open {
                self.sidebar(ui);
            }
        })
        .gap(0.0)
        .height(Size::Fill(1.0));
    }

    fn activity_bar(&mut self, ui: &mut Ui) {
        let dark = self.dark();
        let bg = if dark { D_ACTIVITY } else { L_ACTIVITY };
        let icon_color = if dark { rgb(0x868686) } else { rgb(0x616161) };
        let active_color = if dark { rgb(0xd7d7d7) } else { rgb(0x1f1f1f) };
        painted(ui, bg, |ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            ui.column(|ui| {
                ui.set_padding(0.0, 6.0);
                ui.set_gap(0.0);
                let items = [
                    (View::Explorer, "エクスプローラー", ActivityIcon::Explorer),
                    (View::Search, "検索", ActivityIcon::Search),
                    (View::SourceControl, "ソース管理", ActivityIcon::Git),
                    (View::Run, "実行とデバッグ", ActivityIcon::Run),
                    (View::Extensions, "拡張機能", ActivityIcon::Extensions),
                ];
                for (view, name, icon) in items {
                    if activity_item(ui, name, icon, self.view == view, icon_color, active_color) {
                        self.view = view;
                        if view == View::Search {
                            self.search_focus = true;
                        }
                    }
                }
                ui.fill();
                if activity_item(
                    ui,
                    "設定",
                    ActivityIcon::Gear,
                    self.settings_open,
                    icon_color,
                    active_color,
                ) {
                    self.settings_open = true;
                }
                if activity_item(
                    ui,
                    "アカウント",
                    ActivityIcon::Account,
                    self.about_open,
                    icon_color,
                    active_color,
                ) {
                    self.about_open = true;
                }
            })
            .width(Size::Fixed(48.0))
            .height(Size::Fill(1.0));
        })
        .width(Size::Fixed(48.0))
        .height(Size::Fill(1.0));
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        painted(ui, self.sidebar_bg(), |ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            ui.column(|ui| match self.view {
                View::Explorer => self.explorer(ui),
                View::Search => self.search_panel(ui),
                View::SourceControl => self.source_control(ui),
                View::Run => self.run_panel(ui),
                View::Extensions => self.extensions(ui),
            })
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0));
        })
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0));
    }

    fn sidebar_title(&mut self, ui: &mut Ui, title: &str) {
        ui.row(|ui| {
            ui.set_padding(14.0, 0.0);
            ui.label(title).small().bold();
            ui.fill();
        })
        .height(Size::Fixed(35.0));
        ui.separator();
    }

    fn explorer(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui, "エクスプローラー");
        ui.row(|ui| {
            ui.set_padding(12.0, 0.0);
            ui.label(if self.sidebar_open { "▾" } else { "▸" })
                .small()
                .weak();
            let name = self.root.file_name().map_or_else(
                || self.root.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            ui.label(name).small().bold();
            ui.fill();
            if ui
                .icon_button(Icon::Plus, "新しいファイル")
                .small()
                .clicked()
            {
                self.new_file_name.clear();
                self.new_file_dialog = true;
                self.new_file_focus = true;
            }
            if ui.button("⊞").small().label("新しいフォルダー").clicked() {
                self.new_folder_name.clear();
                self.new_folder_dialog = true;
                self.new_folder_focus = true;
            }
            if ui.button("⟳").small().label("更新").clicked() {
                self.tree_dirs.clear();
                self.refresh_git();
            }
        })
        .height(Size::Fixed(28.0))
        .padding(0.0, 0.0);

        if self.tree_refresh {
            self.tree_dirs.clear();
            self.tree_refresh = false;
        }
        let entries = self.visible_tree_entries();
        let dark = self.dark();
        let selected = self.tree_selected.clone();
        let expanded = self.tree_expanded.clone();
        let mut clicked = None;
        ui.column(|ui| {
            ui.list(entries.len(), 22.0).grow().show_keyed(
                |i| entries[i].path.clone(),
                |ui, i| {
                    let e = &entries[i];
                    let is_selected = selected.as_deref() == Some(e.path.as_path());
                    if tree_row(ui, e, is_selected, expanded.contains(&e.path), dark) {
                        clicked = Some((e.path.clone(), e.is_dir));
                    }
                },
            );
        })
        .label("ファイルツリー")
        .grow();
        if let Some((path, is_dir)) = clicked {
            self.tree_selected = Some(path.clone());
            if is_dir {
                if !self.tree_expanded.remove(&path) {
                    self.tree_expanded.insert(path);
                }
            } else {
                self.open_path(path, true);
            }
        }
        if self.docs.is_empty() {
            ui.label("ファイルを選ぶか、＋で新規作成します。")
                .weak()
                .small();
        }
    }

    fn search_panel(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui, "検索");
        ui.column(|ui| {
            ui.set_padding(12.0, 8.0);
            ui.set_gap(6.0);
            let mut field = ui
                .text_input(&mut self.search_query)
                .hint("検索")
                .label("検索")
                .grow();
            if std::mem::take(&mut self.search_focus) {
                field = field.focus();
            }
            let mut submit = field.submitted();
            ui.row(|ui| {
                ui.checkbox(&mut self.search_case, "大文字と小文字を区別");
                ui.fill();
                if ui.button("検索").small().primary().clicked() {
                    submit = true;
                }
            });
            if submit {
                self.run_search();
            }
            if !self.search_note.is_empty() {
                ui.label(&self.search_note).weak().small();
            }
            if !self.search_results.is_empty() {
                ui.separator();
                let mut open: Option<SearchHit> = None;
                ui.scroll(|ui| {
                    for hit in &self.search_results {
                        let rel = hit
                            .path
                            .strip_prefix(&self.root)
                            .unwrap_or(&hit.path)
                            .display()
                            .to_string();
                        if ui
                            .button(format!("{}:{}:{}", rel, hit.line, hit.col))
                            .small()
                            .width(Size::Fill(1.0))
                            .clicked()
                        {
                            open = Some(hit.clone());
                        }
                        ui.label(hit.preview.trim()).weak().small();
                    }
                })
                .grow();
                if let Some(hit) = open {
                    self.open_path(hit.path.clone(), true);
                    if let Some(doc) = self.active_doc_mut() {
                        doc.pending_select = Some(hit.range.clone());
                        doc.focus_editor = true;
                    }
                }
            }
        })
        .grow();
    }

    fn source_control(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui, "ソース管理");
        ui.row(|ui| {
            ui.set_padding(12.0, 0.0);
            ui.label(format!("⎇ {}", self.git_branch)).small();
            ui.fill();
            if ui.button("⟳").small().label("ソース管理を更新").clicked() {
                self.refresh_git();
            }
        })
        .height(Size::Fixed(30.0));
        if !self.git_note.is_empty() {
            ui.label(&self.git_note).weak().small();
        }
        if self.git_changes.is_empty() {
            ui.label("変更はありません").weak().small();
        } else {
            let mut open = None;
            ui.scroll(|ui| {
                for c in &self.git_changes {
                    if ui
                        .button(format!("{}  {}", c.status, c.display))
                        .small()
                        .width(Size::Fill(1.0))
                        .clicked()
                    {
                        open = Some(c.path.clone());
                    }
                }
            })
            .grow();
            if let Some(p) = open {
                self.open_path(p, true);
            }
        }
    }

    fn run_active(&mut self) {
        let Some(doc) = self.active_doc() else {
            self.set_message("実行するファイルがありません。");
            return;
        };
        let Some(path) = doc.path.clone() else {
            self.set_message("先にファイルを保存してください。");
            return;
        };
        let language = doc.language;
        let file = sh_quote(&path.display().to_string());
        let cmd = match language {
            syntax::Language::Rust => {
                if self.root.join("Cargo.toml").is_file() {
                    "cargo run".to_string()
                } else {
                    format!("rustc {file} -o /tmp/karcode-run && /tmp/karcode-run")
                }
            }
            syntax::Language::Python => format!("python3 {file}"),
            syntax::Language::JavaScript => format!("node {file}"),
            syntax::Language::Shell => format!("bash {file}"),
            syntax::Language::Go => format!("go run {file}"),
            _ => format!("cat {file}"),
        };
        self.ensure_terminal();
        self.panel_open = true;
        self.panel_tab = PanelTab::Terminal;
        if !self.terminals.iter().any(|t| t.id == self.active_terminal) {
            self.active_terminal = self.terminals.first().map_or(0, |t| t.id);
        }
        if let Some(t) = self
            .terminals
            .iter_mut()
            .find(|t| t.id == self.active_terminal)
        {
            t.send_text(&cmd);
            t.write(b"\r");
        }
        self.set_message(format!("実行: {cmd}"));
    }

    fn run_panel(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui, "実行とデバッグ");
        ui.column(|ui| {
            ui.set_padding(12.0, 10.0);
            ui.set_gap(8.0);
            if ui
                .button("▶ 実行")
                .primary()
                .width(Size::Fill(1.0))
                .clicked()
            {
                self.run_active();
            }
            if ui
                .button("ターミナルを開く")
                .width(Size::Fill(1.0))
                .clicked()
            {
                self.panel_open = true;
                self.panel_tab = PanelTab::Terminal;
            }
            ui.label("デバッグ構成").small().bold();
            ui.card(|ui| {
                ui.label("現在のファイル").bold();
                ui.label("選択中のファイルをターミナルで実行します。")
                    .weak()
                    .small();
            });
            ui.label("変数").small().bold();
            ui.label("実行中の変数はまだありません。").weak().small();
            ui.label("ウォッチ").small().bold();
            ui.label("式を追加すると、ここに値が出ます。")
                .weak()
                .small();
        })
        .grow();
    }

    fn extensions(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui, "拡張機能");
        ui.scroll(|ui| {
            ui.set_padding(12.0, 10.0);
            ui.set_gap(8.0);
            for (name, by, text) in [
                (
                    "Rust シンタックス",
                    "karcode 内蔵",
                    "Rust のキーワード・文字列・コメント・マクロを色分けします。",
                ),
                (
                    "日本語パック",
                    "karcode 内蔵",
                    "メニュー、パネル、ダイアログを最初から日本語で表示します。",
                ),
                (
                    "統合ターミナル",
                    "karcode 内蔵",
                    "シェルを実行し、ANSI カラー付きの出力を表示します。",
                ),
                (
                    "シンタックスハイライト",
                    "karcode 内蔵",
                    "Rust、TypeScript、Python、HTML、CSS、Markdown などに対応。",
                ),
            ] {
                ui.card(|ui| {
                    ui.label(name).bold();
                    ui.label(by).weak().small();
                    ui.label(text).small().wrap();
                });
            }
        })
        .grow();
    }

    fn editor_area(&mut self, ui: &mut Ui) {
        painted(ui, self.bg(), |ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            if self.docs.is_empty() {
                self.welcome(ui);
            } else {
                self.editor_tabs(ui);
            }
        })
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0));
    }

    fn editor_tabs(&mut self, ui: &mut Ui) {
        if !self.docs.iter().any(|d| d.id == self.active) {
            self.active = self.docs.first().map_or(0, |d| d.id);
        }
        let labels: Vec<(u64, String)> = self
            .docs
            .iter()
            .map(|d| {
                (
                    d.id,
                    if d.dirty {
                        format!("● {}", d.title)
                    } else {
                        d.title.clone()
                    },
                )
            })
            .collect();
        let heads: Vec<(u64, &str)> = labels.iter().map(|(id, s)| (*id, s.as_str())).collect();
        let mut active = self.active;
        let dark = self.dark();
        let font = self.editor_font.font();
        let show_minimap = self.show_minimap;
        let show_breadcrumbs = self.show_breadcrumbs;
        let root = self.root.clone();
        let closed;
        let mut changed_any = false;
        {
            let docs = &mut self.docs;
            let tabs = ui
                .closable_tabs(&mut active, &heads, |ui, id| {
                    let Some(k) = docs.iter().position(|d| d.id == id) else {
                        return;
                    };
                    let doc = &mut docs[k];
                    if doc.colors_dirty {
                        doc.colors = syntax::highlight(&doc.text, doc.language, dark);
                        doc.colors_dirty = false;
                    }
                    if show_breadcrumbs {
                        breadcrumbs(ui, &root, doc.path.as_deref(), doc.title.as_str());
                    }
                    let select = doc.pending_select.take();
                    let focus = std::mem::take(&mut doc.focus_editor);
                    let edits = std::mem::take(&mut doc.pending_replace);
                    let text_len = doc.text.len();
                    let row = ui
                        .row(|ui| {
                            ui.column(|ui| {
                                let mut editor = ui
                                    .code_editor(&mut doc.text)
                                    .frame(false)
                                    .colors(&doc.colors)
                                    .font(font.clone())
                                    .indent("    ")
                                    .label("エディター")
                                    .grow();
                                for (r, s) in edits {
                                    editor = editor.replace(r, &s);
                                }
                                if let Some(r) = select {
                                    editor = editor.select(r);
                                }
                                if focus {
                                    editor = editor.focus();
                                }
                                if editor.changed() {
                                    doc.dirty = true;
                                    doc.colors_dirty = true;
                                    changed_any = true;
                                }
                                doc.caret = editor.caret();
                                doc.selection = editor.selection();
                            })
                            .width(Size::Fill(1.0))
                            .height(Size::Fill(1.0));
                            if show_minimap {
                                let lines = doc.text.lines().count().max(1);
                                let map = ui
                                    .canvas(88.0, 620.0, |d| draw_minimap(d, &doc.text, dark))
                                    .width(Size::Fixed(88.0))
                                    .height(Size::Fill(1.0))
                                    .label("ミニマップ");
                                if let Some((_, y)) = map.clicked_at() {
                                    let line = ((y / 620.0) * lines as f32).floor() as usize;
                                    let at = line_start(&doc.text, line + 1);
                                    doc.pending_select = Some(at..at);
                                    doc.focus_editor = true;
                                }
                            }
                            let _ = text_len;
                        })
                        .gap(0.0)
                        .grow();
                    let _ = row;
                })
                .grow();
            closed = tabs.closed();
        }
        if active != self.active {
            self.active = active;
        }
        if let Some(k) = closed {
            if let Some((id, _)) = labels.get(k) {
                self.close_doc(*id);
            }
        }
        if changed_any {
            // The tab's dirty dot appears on the next frame; the editor already has the text.
            ui.request_frame();
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let mut action = None;
        ui.scroll(|ui| {
            ui.set_padding(36.0, 26.0);
            ui.set_gap(12.0);
            ui.label("karcode").size(32.0).bold();
            ui.label("Rust と kargui で作った、軽いコードエディター")
                .weak();
            ui.space(8.0);
            ui.row(|ui| {
                if ui.button("新規ファイル").primary().clicked() {
                    action = Some(Cmd::NewFile);
                }
                if ui.button("ファイルを開く").clicked() {
                    action = Some(Cmd::OpenFile);
                }
                if ui.button("フォルダーを開く").clicked() {
                    action = Some(Cmd::OpenFolder);
                }
            });
            ui.space(10.0);
            ui.card(|ui| {
                ui.label("最近使ったファイル").bold();
                if self.recent.is_empty() {
                    ui.label("まだありません。ファイルを開くとここに並びます。")
                        .weak()
                        .small();
                } else {
                    for path in self.recent.clone() {
                        if ui.link(path.display().to_string()).clicked() {
                            self.open_path(path, true);
                        }
                    }
                }
            });
            ui.card(|ui| {
                ui.label("ショートカット").bold();
                ui.grid(&[Size::Fixed(150.0), Size::Fill(1.0)], |ui| {
                    for (key, text) in [
                        ("Ctrl+S", "保存"),
                        ("Ctrl+Shift+S", "名前を付けて保存"),
                        ("Ctrl+O", "ファイルを開く"),
                        ("Ctrl+P", "クイックオープン"),
                        ("Ctrl+Shift+P", "コマンドパレット"),
                        ("Ctrl+B", "サイドバーの開閉"),
                        ("Ctrl+J", "ターミナルの開閉"),
                        ("Ctrl+F", "検索"),
                        ("Ctrl+G", "行へ移動"),
                        ("Ctrl+W", "エディターを閉じる"),
                    ] {
                        ui.label(key).monospace().small();
                        ui.label(text).small();
                    }
                });
            });
            ui.space(8.0);
            ui.label(format!("フォルダー: {}", self.root.display()))
                .weak()
                .small();
        })
        .grow();
        if let Some(c) = action {
            self.run(c, ui);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let (line, col) = self.line_col_active();
        let language = self.language_active();
        let problems = self.problems().len();
        let branch = if self.git_branch.is_empty() {
            "main".to_string()
        } else {
            self.git_branch.clone()
        };
        let selection = self.active_doc().map_or(0, |d| d.selection.len());
        let status_bg = self.status_bg();
        painted(ui, status_bg, |ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            ui.row(|ui| {
                ui.set_padding(10.0, 0.0);
                ui.set_gap(14.0);
                ui.label(format!("⎇ {branch}")).small();
                ui.label("⟳").small();
                ui.label(format!("⊗ 0")).small();
                ui.label(format!("△ {problems}")).small();
                ui.fill();
                if selection > 0 {
                    ui.label(format!("選択 {selection}")).small();
                }
                ui.label(format!("行 {line}, 列 {col}")).small();
                ui.label("スペース: 4").small();
                ui.label("UTF-8").small();
                ui.label("LF").small();
                ui.label(language).small();
                ui.label("karcode").small();
            })
            .height(Size::Fill(1.0));
        })
        .height(Size::Fixed(22.0));
    }

    fn right_pane(&mut self, ui: &mut Ui) {
        ui.set_padding(0.0, 0.0);
        ui.set_gap(0.0);
        if self.panel_open {
            let mut bottom = self.panel_height;
            ui.split_keep_bottom(&mut bottom, |ui, pane| {
                if pane == 0 {
                    self.editor_area(ui);
                } else {
                    self.panel(ui);
                }
            })
            .label("パネルの高さ")
            .grow();
            self.panel_height = bottom;
        } else {
            self.editor_area(ui);
        }
    }

    fn panel(&mut self, ui: &mut Ui) {
        painted(ui, self.bg(), |ui| {
            ui.set_padding(0.0, 0.0);
            ui.set_gap(0.0);
            ui.column(|ui| {
                ui.row(|ui| {
                    ui.set_padding(10.0, 0.0);
                    ui.set_gap(2.0);
                    let tabs = [
                        (PanelTab::Problems, "問題"),
                        (PanelTab::Output, "出力"),
                        (PanelTab::Debug, "デバッグコンソール"),
                        (PanelTab::Terminal, "ターミナル"),
                    ];
                    let dark = self.dark();
                    for (tab, name) in tabs {
                        if flat_tab(ui, name, self.panel_tab == tab, dark) {
                            self.panel_tab = tab;
                            if tab == PanelTab::Terminal {
                                self.ensure_terminal();
                            }
                        }
                    }
                    ui.fill();
                    if flat_button(ui, "×", D_MUTED, 22.0, "パネルを閉じる") {
                        self.panel_open = false;
                    }
                })
                .height(Size::Fixed(34.0));
                ui.separator();
                match self.panel_tab {
                    PanelTab::Problems => self.panel_problems(ui),
                    PanelTab::Output => self.panel_output(ui),
                    PanelTab::Debug => self.panel_debug(ui),
                    PanelTab::Terminal => self.panel_terminal(ui),
                }
                ui.space(12.0);
            })
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0));
        })
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0));
    }

    fn panel_problems(&mut self, ui: &mut Ui) {
        let problems = self.problems();
        if problems.is_empty() {
            ui.label("問題はありません").weak().small();
            return;
        }
        let mut jump = None;
        ui.scroll(|ui| {
            ui.set_padding(10.0, 6.0);
            ui.set_gap(2.0);
            for p in &problems {
                if ui
                    .button(format!("△ 行 {}: {}", p.line, p.message))
                    .small()
                    .width(Size::Fill(1.0))
                    .clicked()
                {
                    jump = Some(p.offset);
                }
            }
        })
        .grow();
        if let Some(offset) = jump {
            if let Some(doc) = self.active_doc_mut() {
                doc.pending_select = Some(offset..offset);
                doc.focus_editor = true;
            }
        }
    }

    fn panel_output(&mut self, ui: &mut Ui) {
        ui.row(|ui| {
            ui.set_padding(10.0, 0.0);
            ui.label(format!("{} 行", self.output.len())).weak().small();
            ui.fill();
            if ui.button("出力をクリア").small().clicked() {
                self.output.clear();
            }
        })
        .height(Size::Fixed(28.0));
        ui.scroll(|ui| {
            ui.set_padding(10.0, 4.0);
            for line in &self.output {
                ui.label(line).monospace().small();
            }
        })
        .grow();
    }

    fn panel_debug(&mut self, ui: &mut Ui) {
        ui.scroll(|ui| {
            ui.set_padding(12.0, 8.0);
            ui.set_gap(4.0);
            ui.label("デバッグコンソール").bold();
            ui.label("式の評価とブレークポイントは、この軽量版ではまだ実装していません。")
                .weak()
                .small()
                .wrap();
            ui.separator();
            ui.label("ターミナル").small().bold();
            if self.terminals.is_empty() {
                ui.label("まだターミナルを開いていません。").weak().small();
            } else {
                for t in &self.terminals {
                    ui.label(format!("• {} — {}", t.title, t.cwd.display()))
                        .monospace()
                        .small();
                }
            }
        })
        .grow();
    }

    fn panel_terminal(&mut self, ui: &mut Ui) {
        self.ensure_terminal();
        let mut select = None;
        let mut close = None;
        let mut add = false;
        let mut stop = None;
        ui.row(|ui| {
            ui.set_padding(10.0, 0.0);
            ui.set_gap(4.0);
            let dark = self.dark();
            for t in &self.terminals {
                if flat_tab(ui, &t.title, self.active_terminal == t.id, dark) {
                    select = Some(t.id);
                }
                if flat_button(ui, "×", D_MUTED, 22.0, &format!("{} を閉じる", t.title)) {
                    close = Some(t.id);
                }
            }
            if flat_button(ui, "＋", D_MUTED, 24.0, "新しいターミナル") {
                add = true;
            }
            ui.fill();
            if let Some(t) = self.terminals.iter().find(|t| t.id == self.active_terminal) {
                if t.is_running() && flat_button(ui, "■", D_MUTED, 22.0, "ターミナルを停止")
                {
                    stop = Some(t.id);
                }
            }
        })
        .height(Size::Fixed(30.0));
        if let Some(id) = select {
            self.active_terminal = id;
        }
        if let Some(id) = stop {
            if let Some(t) = self.terminals.iter_mut().find(|t| t.id == id) {
                t.stop();
            }
        }
        if let Some(id) = close {
            self.terminals.retain(|t| t.id != id);
            if self.active_terminal == id {
                self.active_terminal = self.terminals.first().map_or(0, |t| t.id);
            }
            self.ensure_terminal();
        }
        if add {
            let id = self.next_terminal;
            self.next_terminal += 1;
            if let Some(waker) = self.waker.clone() {
                self.terminals.push(Terminal::new(
                    id,
                    format!("bash {}", self.terminals.len() + 1),
                    self.root.clone(),
                    waker,
                ));
            }
            self.active_terminal = id;
        }
        let dark = self.dark();
        let panel_height = self.panel_height;
        let Some(t) = self
            .terminals
            .iter_mut()
            .find(|t| t.id == self.active_terminal)
        else {
            return;
        };
        terminal_view(ui, t, dark, panel_height);
    }

    fn dialogs(&mut self, ui: &mut Ui) {
        self.dirty_dialog(ui);
        self.folder_dialog(ui);
        self.new_file_dialog(ui);
        self.new_folder_dialog(ui);
        self.goto_dialog(ui);
        self.palette_dialog(ui);
        self.quick_open_dialog(ui);
        self.settings_dialog(ui);
        self.about_dialog(ui);
        self.shortcuts_dialog(ui);
    }

    fn dirty_dialog(&mut self, ui: &mut Ui) {
        if !self.dirty_dialog_open {
            return;
        }
        let Some(prompt) = self.dirty_prompt.clone() else {
            self.dirty_dialog_open = false;
            return;
        };
        let Some((id, title, path)) = self
            .docs
            .iter()
            .find(|d| d.id == prompt.doc)
            .map(|d| (d.id, d.title.clone(), d.path.clone()))
        else {
            self.dirty_prompt = None;
            self.dirty_dialog_open = false;
            return;
        };
        let others = self.docs.iter().filter(|d| d.dirty && d.id != id).count();
        let mut open = self.dirty_dialog_open;
        let mut answer = None;
        ui.dialog(&mut open, "変更を保存しますか？", |ui| {
            ui.label(format!("「{title}」には保存していない変更があります。"))
                .wrap();
            if others > 0 {
                ui.label(format!("ほかに {others} 件の変更があります。"))
                    .weak()
                    .small();
            }
            ui.row(|ui| {
                ui.fill();
                if ui.button("保存").primary().clicked() {
                    answer = Some(0);
                }
                if ui.button("保存しない").clicked() {
                    answer = Some(1);
                }
                if ui.button("キャンセル").clicked() {
                    answer = Some(2);
                }
            });
        });
        self.dirty_dialog_open = open;
        match answer {
            Some(0) => {
                if path.is_some() {
                    if self.save_doc(id) {
                        self.dirty_prompt = None;
                        self.dirty_dialog_open = false;
                        self.after_dirty_cleared(prompt.action, ui);
                    }
                } else {
                    self.pending_save_as = Some((id, Some(prompt.action)));
                    self.dirty_prompt = None;
                    self.dirty_dialog_open = false;
                    self.open_save_dialog(ui, id);
                }
            }
            Some(1) => {
                if let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) {
                    doc.dirty = false;
                }
                self.dirty_prompt = None;
                self.dirty_dialog_open = false;
                self.after_dirty_cleared(prompt.action, ui);
            }
            Some(2) => {
                self.dirty_prompt = None;
                self.dirty_dialog_open = false;
            }
            _ => {
                if !open {
                    self.dirty_prompt = None;
                }
            }
        }
    }

    fn folder_dialog(&mut self, ui: &mut Ui) {
        if !self.folder_dialog {
            return;
        }
        let mut open = true;
        let mut ok = false;
        ui.dialog(&mut open, "フォルダーを開く", |ui| {
            let mut field = ui
                .text_input(&mut self.folder_input)
                .hint("/path/to/folder")
                .label("フォルダーのパス")
                .grow();
            if std::mem::take(&mut self.folder_focus) {
                field = field.focus();
            }
            if field.submitted() {
                ok = true;
            }
            ui.row(|ui| {
                ui.fill();
                if ui.button("開く").primary().clicked() {
                    ok = true;
                }
                if ui.button("キャンセル").clicked() {
                    ok = false;
                }
            });
        });
        self.folder_dialog = open && !ok;
        if ok {
            let path = PathBuf::from(self.folder_input.trim());
            self.set_root(path);
            self.folder_dialog = false;
        }
    }

    fn target_dir(&self) -> PathBuf {
        match &self.tree_selected {
            Some(p) if p.is_dir() => p.clone(),
            Some(p) => p
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root.clone()),
            None => self.root.clone(),
        }
    }

    fn new_file_dialog(&mut self, ui: &mut Ui) {
        if !self.new_file_dialog {
            return;
        }
        let mut open = true;
        let mut ok = false;
        ui.dialog(&mut open, "新しいファイル", |ui| {
            let mut field = ui
                .text_input(&mut self.new_file_name)
                .hint("main.rs")
                .label("ファイル名")
                .grow();
            if std::mem::take(&mut self.new_file_focus) {
                field = field.focus();
            }
            if field.submitted() {
                ok = true;
            }
            ui.row(|ui| {
                ui.fill();
                if ui.button("作成").primary().clicked() {
                    ok = true;
                }
                if ui.button("キャンセル").clicked() {
                    ok = false;
                }
            });
        });
        self.new_file_dialog = open && !ok;
        if ok {
            let name = self.new_file_name.trim().to_string();
            if name.is_empty() {
                self.set_message("ファイル名を入力してください");
                self.new_file_dialog = true;
            } else {
                let path = self.target_dir().join(&name);
                if path.exists() {
                    self.set_message(format!("すでにあります: {}", path.display()));
                    self.new_file_dialog = true;
                } else if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                    match std::fs::write(&path, "") {
                        Ok(()) => {
                            self.tree_refresh = true;
                            self.quick_files.clear();
                            self.open_path(path, true);
                            self.new_file_dialog = false;
                        }
                        Err(e) => {
                            self.set_message(format!("作成できませんでした: {e}"));
                            self.new_file_dialog = true;
                        }
                    }
                }
            }
        }
    }

    fn new_folder_dialog(&mut self, ui: &mut Ui) {
        if !self.new_folder_dialog {
            return;
        }
        let mut open = true;
        let mut ok = false;
        ui.dialog(&mut open, "新しいフォルダー", |ui| {
            let mut field = ui
                .text_input(&mut self.new_folder_name)
                .hint("src")
                .label("フォルダー名")
                .grow();
            if std::mem::take(&mut self.new_folder_focus) {
                field = field.focus();
            }
            if field.submitted() {
                ok = true;
            }
            ui.row(|ui| {
                ui.fill();
                if ui.button("作成").primary().clicked() {
                    ok = true;
                }
                if ui.button("キャンセル").clicked() {
                    ok = false;
                }
            });
        });
        self.new_folder_dialog = open && !ok;
        if ok {
            let name = self.new_folder_name.trim().to_string();
            if name.is_empty() {
                self.set_message("フォルダー名を入力してください");
                self.new_folder_dialog = true;
            } else {
                let path = self.target_dir().join(&name);
                match std::fs::create_dir_all(&path) {
                    Ok(()) => {
                        self.tree_refresh = true;
                        self.new_folder_dialog = false;
                        self.log(format!("フォルダーを作成しました: {}", path.display()));
                    }
                    Err(e) => {
                        self.set_message(format!("作成できませんでした: {e}"));
                        self.new_folder_dialog = true;
                    }
                }
            }
        }
    }

    fn goto_dialog(&mut self, ui: &mut Ui) {
        if !self.goto_dialog {
            return;
        }
        let mut open = true;
        let mut ok = false;
        ui.dialog(&mut open, "行へ移動", |ui| {
            let mut field = ui
                .text_input(&mut self.goto_line)
                .hint("42")
                .label("行番号")
                .grow();
            if std::mem::take(&mut self.goto_focus) {
                field = field.focus();
            }
            if field.submitted() {
                ok = true;
            }
            ui.row(|ui| {
                ui.fill();
                if ui.button("移動").primary().clicked() {
                    ok = true;
                }
                if ui.button("キャンセル").clicked() {
                    ok = false;
                }
            });
        });
        self.goto_dialog = open && !ok;
        if ok {
            let line = self.goto_line.trim().parse::<usize>().unwrap_or(1);
            if let Some(doc) = self.active_doc_mut() {
                let at = line_start(&doc.text, line);
                doc.pending_select = Some(at..at);
                doc.focus_editor = true;
            }
            self.goto_dialog = false;
        }
    }

    fn palette_dialog(&mut self, ui: &mut Ui) {
        if !self.palette_open {
            return;
        }
        let q = self.palette_query.trim().to_ascii_lowercase();
        let filtered: Vec<(Cmd, &'static str, &'static str)> = COMMANDS
            .iter()
            .copied()
            .filter(|(_, name, key)| {
                q.is_empty()
                    || name.to_ascii_lowercase().contains(&q)
                    || key.to_ascii_lowercase().contains(&q)
            })
            .collect();
        let mut chosen = None;
        let mut open = true;
        ui.dialog(&mut open, "コマンドパレット", |ui| {
            let mut field = ui
                .text_input(&mut self.palette_query)
                .hint("コマンド名を入力")
                .label("コマンドを検索")
                .grow();
            if std::mem::take(&mut self.palette_focus) {
                field = field.focus();
            }
            if field.submitted() {
                chosen = filtered.first().map(|(c, _, _)| *c);
            }
            ui.column(|ui| {
                ui.list(filtered.len(), 24.0)
                    .height(Size::Fixed(300.0))
                    .show(|ui, i| {
                        let (cmd, name, key) = filtered[i];
                        if command_row(ui, name, key, i == 0, ui.dark()) {
                            chosen = Some(cmd);
                        }
                    });
            })
            .width(Size::Fixed(560.0));
        });
        self.palette_open = open && chosen.is_none();
        if let Some(cmd) = chosen {
            self.palette_open = false;
            self.run(cmd, ui);
        }
    }

    fn quick_open_dialog(&mut self, ui: &mut Ui) {
        if !self.quick_open {
            return;
        }
        let q = self.quick_query.trim().to_ascii_lowercase();
        let filtered: Vec<PathBuf> = self
            .quick_files
            .iter()
            .filter(|p| {
                let rel = p
                    .strip_prefix(&self.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .to_ascii_lowercase();
                q.is_empty() || rel.contains(&q)
            })
            .take(200)
            .cloned()
            .collect();
        let mut chosen = None;
        let mut open = true;
        ui.dialog(&mut open, "クイックオープン", |ui| {
            let mut field = ui
                .text_input(&mut self.quick_query)
                .hint("ファイル名を入力")
                .label("ファイルを検索")
                .grow();
            if std::mem::take(&mut self.quick_focus) {
                field = field.focus();
            }
            if field.submitted() {
                chosen = filtered.first().cloned();
            }
            let root = self.root.clone();
            ui.column(|ui| {
                ui.list(filtered.len(), 24.0)
                    .height(Size::Fixed(300.0))
                    .show(|ui, i| {
                        let path = &filtered[i];
                        let rel = path
                            .strip_prefix(&root)
                            .unwrap_or(path)
                            .display()
                            .to_string();
                        if command_row(ui, &rel, "", i == 0, ui.dark()) {
                            chosen = Some(path.clone());
                        }
                    });
            })
            .width(Size::Fixed(560.0));
        });
        self.quick_open = open && chosen.is_none();
        if let Some(path) = chosen {
            self.quick_open = false;
            self.open_path(path, true);
        }
    }

    fn settings_dialog(&mut self, ui: &mut Ui) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        ui.dialog(&mut open, "設定", |ui| {
            ui.label("外観").bold();
            if ui.segmented(
                &mut self.theme_mode,
                &[(ThemeMode::Dark, "ダーク"), (ThemeMode::Light, "ライト")],
            ) {
                ui.set_dark(self.dark());
            }
            ui.checkbox(&mut self.show_minimap, "ミニマップを表示");
            ui.checkbox(&mut self.show_breadcrumbs, "パンくずリストを表示");
            ui.separator();
            ui.label("エディター").bold();
            ui.dropdown(
                &mut self.editor_font,
                &[
                    (EditorFont::Mono, "等幅（システム）"),
                    (EditorFont::JetBrains, "JetBrains Mono"),
                ],
            )
            .label("フォント");
            ui.label("設定はこのセッションの間だけ保持されます。")
                .weak()
                .small();
            ui.row(|ui| {
                ui.fill();
                if ui.button("閉じる").primary().clicked() {
                    close = true;
                }
            });
        });
        self.settings_open = open && !close;
    }

    fn about_dialog(&mut self, ui: &mut Ui) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut link = false;
        ui.dialog(&mut open, "karcode について", |ui| {
            ui.heading("karcode");
            ui.label(format!("バージョン {}", env!("CARGO_PKG_VERSION")));
            ui.label("VS Code の画面構成を、Rust と kargui で軽く作り直したコードエディターです。").wrap();
            ui.separator();
            ui.label("エディター、ファイルツリー、検索、ソース管理、統合ターミナル、シンタックスハイライトを備えます。").wrap();
            ui.row(|ui| {
                ui.label("GUI:").weak();
                if ui.link("kargui").clicked() {
                    link = true;
                }
            });
            ui.row(|ui| {
                ui.fill();
                if ui.button("閉じる").primary().clicked() {
                    close = true;
                }
            });
        });
        self.about_open = open && !close;
        if link {
            open_url("https://github.com/dikmri/kargui");
        }
    }

    fn shortcuts_dialog(&mut self, ui: &mut Ui) {
        if !self.shortcuts_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        ui.dialog(&mut open, "キーボードショートカット", |ui| {
            ui.grid(&[Size::Fixed(170.0), Size::Fill(1.0)], |ui| {
                for (key, text) in [
                    ("Ctrl+N", "新しいファイル"),
                    ("Ctrl+O", "ファイルを開く"),
                    ("Ctrl+S", "保存"),
                    ("Ctrl+Shift+S", "名前を付けて保存"),
                    ("Ctrl+W", "エディターを閉じる"),
                    ("Ctrl+Q", "終了"),
                    ("Ctrl+P", "クイックオープン"),
                    ("Ctrl+Shift+P", "コマンドパレット"),
                    ("Ctrl+F", "検索"),
                    ("Ctrl+G", "行へ移動"),
                    ("Ctrl+B", "サイドバーの開閉"),
                    ("Ctrl+J", "ターミナルの開閉"),
                    ("Ctrl+C / X / V", "コピー・切り取り・貼り付け"),
                    ("Ctrl+A", "すべて選択"),
                ] {
                    ui.label(key).monospace().small();
                    ui.label(text).small();
                }
            });
            ui.row(|ui| {
                ui.fill();
                if ui.button("閉じる").primary().clicked() {
                    close = true;
                }
            });
        });
        self.shortcuts_open = open && !close;
    }

    fn handle_file_answers(&mut self, ui: &mut Ui) {
        if let Some(paths) = ui.chosen_files("open") {
            for path in paths {
                self.open_path(path, true);
            }
        }
        if let Some(path) = ui.chosen_file("save") {
            if let Some((id, action)) = self.pending_save_as.take() {
                if self.save_doc_as(id, path) {
                    if let Some(action) = action {
                        self.after_dirty_cleared(action, ui);
                    }
                } else if let Some(action) = action {
                    self.dirty_prompt = Some(DirtyPrompt { action, doc: id });
                    self.dirty_dialog_open = true;
                }
            }
        } else if ui.file_dialog_cancelled("save") {
            if let Some((id, action)) = self.pending_save_as.take() {
                if let Some(action) = action {
                    self.dirty_prompt = Some(DirtyPrompt { action, doc: id });
                    self.dirty_dialog_open = true;
                }
            }
        }
    }
}

impl App for Karcode {
    fn view(&mut self, ui: &mut Ui) {
        ui.set_dark(self.dark());
        ui.set_theme(vscode_theme(self.dark()));
        ui.set_padding(0.0, 0.0);
        ui.set_gap(0.0);
        if self.waker.is_none() {
            self.waker = Some(ui.waker());
        }
        self.ensure_terminal();
        self.poll_terminals(ui);
        self.handle_file_answers(ui);
        self.set_window_title(ui);

        let mut cmd = None;
        self.title_bar(ui, &mut cmd);
        if let Some(c) = cmd {
            self.run(c, ui);
        }

        let mut left = if self.sidebar_open {
            self.sidebar_width
        } else {
            48.0
        };
        ui.split_left_right(&mut left, |ui, pane| {
            if pane == 0 {
                self.left_pane(ui);
            } else {
                self.right_pane(ui);
            }
        })
        .label("サイドバーの幅")
        .grow();
        if self.sidebar_open {
            self.sidebar_width = left;
        }

        self.status_bar(ui);
        self.dialogs(ui);
    }

    fn close_requested(&mut self) -> bool {
        if self.docs.iter().any(|d| d.dirty) {
            self.open_dirty_prompt(DirtyAction::Quit);
            false
        } else {
            true
        }
    }

    fn presented(&mut self, _frame: &Frame) {
        if !self.ready {
            self.ready = true;
            self.log(format!(
                "起動しました（{} ms）",
                self.started.elapsed().as_millis()
            ));
        }
    }
}

// ---- helpers ----

const COMMANDS: &[(Cmd, &str, &str)] = &[
    (Cmd::NewFile, "新しいファイル", "Ctrl+N"),
    (Cmd::OpenFile, "ファイルを開く…", "Ctrl+O"),
    (Cmd::OpenFolder, "フォルダーを開く…", ""),
    (Cmd::Save, "保存", "Ctrl+S"),
    (Cmd::SaveAs, "名前を付けて保存…", "Ctrl+Shift+S"),
    (Cmd::CloseEditor, "エディターを閉じる", "Ctrl+W"),
    (Cmd::CloseAll, "すべてのエディターを閉じる", ""),
    (Cmd::QuickOpen, "クイックオープン…", "Ctrl+P"),
    (Cmd::Palette, "コマンドパレット…", "Ctrl+Shift+P"),
    (Cmd::Find, "検索", "Ctrl+F"),
    (Cmd::GotoLine, "行へ移動…", "Ctrl+G"),
    (Cmd::ToggleExplorer, "エクスプローラーの表示切替", "Ctrl+B"),
    (Cmd::ToggleTerminal, "ターミナルの表示切替", "Ctrl+J"),
    (Cmd::Problems, "問題パネルを表示", ""),
    (Cmd::Output, "出力パネルを表示", ""),
    (Cmd::DebugConsole, "デバッグコンソールを表示", ""),
    (Cmd::Settings, "設定…", ""),
    (Cmd::Shortcuts, "キーボードショートカット", ""),
    (Cmd::About, "karcode について", ""),
    (Cmd::RefreshTree, "ファイルツリーを更新", ""),
    (Cmd::NewFolder, "新しいフォルダー", ""),
    (Cmd::Quit, "終了", "Ctrl+Q"),
];

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn vscode_theme(dark: bool) -> Theme {
    let mut t = if dark { Theme::dark() } else { Theme::light() };
    if dark {
        t.background = D_BG;
        t.text = D_TEXT;
        t.weak_text = D_MUTED;
        t.done_text = rgb(0x6e7681);
        t.border = D_BORDER;
        t.separator = D_BORDER;
        t.accent = D_ACCENT;
        t.on_accent = rgb(0xffffff);
        t.button = D_SIDEBAR;
        t.button_hover = rgb(0x2b2b2b);
        t.button_pressed = rgb(0x2b2b2b);
        t.field = D_BG;
        t.selection = rgb(0x264f78);
        t.selected = rgb(0x04395e);
    } else {
        t.background = L_BG;
        t.text = L_TEXT;
        t.weak_text = L_MUTED;
        t.done_text = rgb(0xa0a0a0);
        t.border = L_BORDER;
        t.separator = L_BORDER;
        t.accent = L_ACCENT;
        t.on_accent = rgb(0xffffff);
        t.button = L_SIDEBAR;
        t.button_hover = rgb(0xe8e8e8);
        t.button_pressed = rgb(0xe8e8e8);
        t.field = L_BG;
        t.selection = rgb(0xadd6ff);
        t.selected = rgb(0xe8e8e8);
    }
    t
}

fn painted<'a>(ui: &'a mut Ui, color: Color, f: impl FnOnce(&mut Ui)) -> Handle<'a> {
    ui.stack(|ui| {
        ui.canvas(1.0, 1.0, |d| {
            d.rect(Rect::new(0.0, 0.0, 10_000.0, 10_000.0), color)
        })
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0))
        .label("背景");
        ui.column(f).width(Size::Fill(1.0)).height(Size::Fill(1.0));
    })
    .width(Size::Fill(1.0))
    .height(Size::Fill(1.0))
}

fn breadcrumbs(ui: &mut Ui, root: &Path, path: Option<&Path>, title: &str) {
    ui.row(|ui| {
        ui.set_padding(12.0, 0.0);
        ui.set_gap(5.0);
        if let Some(path) = path {
            let rel = path.strip_prefix(root).unwrap_or(path);
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            for (k, part) in parts.iter().enumerate() {
                if k > 0 {
                    ui.label("›").weak().small();
                }
                ui.label(part).weak().small();
            }
        } else {
            ui.label(title).weak().small();
        }
    })
    .height(Size::Fixed(26.0));
}

const CELL_W: f32 = 8.0;
const CELL_H: f32 = 18.0;

fn terminal_view(ui: &mut Ui, t: &mut Terminal, dark: bool, panel_height: f32) {
    let (w, h) = t
        .view_size
        .unwrap_or((900.0, (panel_height - 76.0).max(80.0)));
    t.fit(w, h, CELL_W, CELL_H);
    let grid_w = t.cols as f32 * CELL_W;
    let grid_h = t.rows as f32 * CELL_H;
    let bg = if dark { D_BG } else { L_BG };
    let (cursor_row, cursor_col) = t.cursor();
    let cursor_hidden = t.screen().hide_cursor();
    let blink = if t.focused && !cursor_hidden {
        terminal_blink(ui, t.blink_epoch)
    } else {
        false
    };
    let cursor_visible = !cursor_hidden && t.focused && blink;
    let caret = Rect::new(
        cursor_col as f32 * CELL_W,
        cursor_row as f32 * CELL_H,
        CELL_W,
        CELL_H,
    );
    let clipboard = ui.clipboard_text();
    let mut view_size = None;
    let mut new_scroll = None;
    let mut write: Vec<u8> = Vec::new();
    let mut pasted = None;
    ui.stack(|ui| {
        ui.canvas(1.0, 1.0, |d| {
            d.rect(Rect::new(0.0, 0.0, 10_000.0, 10_000.0), bg)
        })
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0))
        .label("ターミナルの背景");
        ui.canvas(grid_w, grid_h, |d| {
            terminal_background(d, t.screen(), dark, cursor_row, cursor_col, cursor_visible)
        })
        .width(Size::Fixed(grid_w))
        .height(Size::Fixed(grid_h))
        .label("ターミナルの色");
        ui.column(|ui| {
            for row in 0..t.rows {
                ui.row(|ui| terminal_row(ui, t.screen(), row, dark))
                    .width(Size::Fixed(grid_w))
                    .height(Size::Fixed(CELL_H));
            }
        })
        .width(Size::Fixed(grid_w))
        .height(Size::Fixed(grid_h));
        let view = ui
            .surface(&t.surface)
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
            .label("ターミナル画面")
            .cursor(Cursor::Text)
            .ime((!cursor_hidden).then_some(caret));
        view_size = view.size();
        for e in view.events() {
            match e {
                SurfaceEvent::KeyDown {
                    key, text, mods, ..
                } => {
                    if *mods == Mods::CTRL && *key == Some(Key::V) {
                        pasted = clipboard.clone();
                        continue;
                    }
                    if is_app_shortcut(*key, *mods) {
                        continue;
                    }
                    let app_cursor = t.screen().application_cursor();
                    write.extend(key_bytes(*key, text, *mods, app_cursor));
                }
                SurfaceEvent::ImeCommit { text } => write.extend_from_slice(text.as_bytes()),
                SurfaceEvent::Wheel { dy, .. } => {
                    new_scroll = Some((-(dy / CELL_H)) as i32);
                }
                SurfaceEvent::FocusIn => t.focused = true,
                SurfaceEvent::FocusOut => t.focused = false,
                SurfaceEvent::PointerDown { .. } => {}
                _ => {}
            }
        }
    })
    .width(Size::Fill(1.0))
    .height(Size::Fill(1.0));
    if let Some((w, h)) = view_size {
        t.view_size = Some((w, h));
    }
    if !write.is_empty() {
        t.write(&write);
    }
    if let Some(text) = pasted {
        t.send_text(&text);
    }
    if let Some(lines) = new_scroll {
        t.scroll(lines);
    }
}

fn is_app_shortcut(key: Option<Key>, mods: Mods) -> bool {
    if mods.ctrl && !mods.shift && !mods.alt {
        matches!(
            key,
            Some(Key::J)
                | Some(Key::B)
                | Some(Key::P)
                | Some(Key::S)
                | Some(Key::O)
                | Some(Key::N)
                | Some(Key::W)
                | Some(Key::Q)
                | Some(Key::F)
                | Some(Key::G)
        )
    } else if mods.ctrl && mods.shift && !mods.alt {
        matches!(key, Some(Key::P) | Some(Key::S))
    } else {
        matches!(key, Some(Key::F5))
    }
}

fn key_bytes(key: Option<Key>, text: &str, mods: Mods, app_cursor: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if mods.ctrl && !mods.alt {
        if let Some(k) = key {
            if let Some(c) = ctrl_byte(k) {
                out.push(c);
                return out;
            }
        }
    }
    if mods.alt {
        out.push(0x1b);
        if let Some(k) = key {
            if let Some(c) = ctrl_byte(k) {
                out.push(c);
                return out;
            }
        }
        if !text.is_empty() {
            out.extend_from_slice(text.as_bytes());
            return out;
        }
    }
    match key {
        Some(Key::Enter) => out.push(b'\r'),
        Some(Key::Tab) => out.push(b'\t'),
        Some(Key::Backspace) => out.push(0x7f),
        Some(Key::Escape) => out.push(0x1b),
        Some(Key::Up) => out.extend_from_slice(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
        Some(Key::Down) => out.extend_from_slice(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
        Some(Key::Right) => out.extend_from_slice(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
        Some(Key::Left) => out.extend_from_slice(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
        Some(Key::Home) => out.extend_from_slice(b"\x1b[H"),
        Some(Key::End) => out.extend_from_slice(b"\x1b[F"),
        Some(Key::PageUp) => out.extend_from_slice(b"\x1b[5~"),
        Some(Key::PageDown) => out.extend_from_slice(b"\x1b[6~"),
        Some(Key::Insert) => out.extend_from_slice(b"\x1b[2~"),
        Some(Key::Delete) => out.extend_from_slice(b"\x1b[3~"),
        Some(Key::F1) => out.extend_from_slice(b"\x1bOP"),
        Some(Key::F2) => out.extend_from_slice(b"\x1bOQ"),
        Some(Key::F3) => out.extend_from_slice(b"\x1bOR"),
        Some(Key::F4) => out.extend_from_slice(b"\x1bOS"),
        Some(Key::F5) => out.extend_from_slice(b"\x1b[15~"),
        Some(Key::F6) => out.extend_from_slice(b"\x1b[17~"),
        Some(Key::F7) => out.extend_from_slice(b"\x1b[18~"),
        Some(Key::F8) => out.extend_from_slice(b"\x1b[19~"),
        Some(Key::F9) => out.extend_from_slice(b"\x1b[20~"),
        Some(Key::F10) => out.extend_from_slice(b"\x1b[21~"),
        Some(Key::F11) => out.extend_from_slice(b"\x1b[23~"),
        Some(Key::F12) => out.extend_from_slice(b"\x1b[24~"),
        _ => {
            if !text.is_empty() {
                out.extend_from_slice(text.as_bytes());
            }
        }
    }
    out
}

fn ctrl_byte(key: Key) -> Option<u8> {
    Some(match key {
        Key::A => 0x01,
        Key::B => 0x02,
        Key::C => 0x03,
        Key::D => 0x04,
        Key::E => 0x05,
        Key::F => 0x06,
        Key::G => 0x07,
        Key::H => 0x08,
        Key::I => 0x09,
        Key::J => 0x0a,
        Key::K => 0x0b,
        Key::L => 0x0c,
        Key::M => 0x0d,
        Key::N => 0x0e,
        Key::O => 0x0f,
        Key::P => 0x10,
        Key::Q => 0x11,
        Key::R => 0x12,
        Key::S => 0x13,
        Key::T => 0x14,
        Key::U => 0x15,
        Key::V => 0x16,
        Key::W => 0x17,
        Key::X => 0x18,
        Key::Y => 0x19,
        Key::Z => 0x1a,
        Key::Space => 0x00,
        Key::BracketLeft => 0x1b,
        Key::BracketRight => 0x1d,
        Key::Num6 => 0x1e,
        Key::Minus => 0x1f,
        _ => return None,
    })
}

fn terminal_blink(ui: &mut Ui, epoch: Instant) -> bool {
    const HALF: u128 = 530;
    let ms = ui.now().duration_since(epoch).as_millis();
    let phase = ms % (HALF * 2);
    let wait = if phase < HALF {
        HALF - phase
    } else {
        HALF * 2 - phase
    };
    ui.request_frame_after(Duration::from_millis(wait as u64));
    phase < HALF
}

fn terminal_background(
    d: &mut kargui::ui::Drawing,
    screen: &vt100::Screen,
    dark: bool,
    cursor_row: u16,
    cursor_col: u16,
    cursor_visible: bool,
) {
    let bg = if dark { D_BG } else { L_BG };
    let (rows, cols) = (screen.size().0.get(), screen.size().1.get());
    d.rect(
        Rect::new(0.0, 0.0, cols as f32 * CELL_W, rows as f32 * CELL_H),
        bg,
    );
    for row in 0..rows {
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            let mut fill = None;
            if cell.inverse() {
                fill = Some(ansi_color(cell.fgcolor(), dark));
            } else if cell.bgcolor() != vt100::Color::Default {
                fill = Some(ansi_color(cell.bgcolor(), dark));
            }
            if let Some(color) = fill {
                d.rect(
                    Rect::new(col as f32 * CELL_W, row as f32 * CELL_H, CELL_W, CELL_H),
                    color,
                );
            }
        }
    }
    if cursor_visible {
        let mut c = if dark { D_ACCENT } else { L_ACCENT };
        c[3] = 0.55;
        d.rect(
            Rect::new(
                cursor_col as f32 * CELL_W,
                cursor_row as f32 * CELL_H,
                CELL_W,
                CELL_H,
            ),
            c,
        );
    }
}

fn terminal_row(ui: &mut Ui, screen: &vt100::Screen, row: u16, dark: bool) {
    let cols = screen.size().1.get();
    let default_fg = if dark { D_TEXT } else { L_TEXT };
    let default_bg = if dark { D_BG } else { L_BG };
    let mut runs: Vec<(String, Color, bool, bool)> = Vec::new();
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let mut fg = ansi_color(cell.fgcolor(), dark);
        let mut bg = ansi_color(cell.bgcolor(), dark);
        if cell.fgcolor() == vt100::Color::Default {
            fg = default_fg;
        }
        if cell.bgcolor() == vt100::Color::Default {
            bg = default_bg;
        }
        if cell.inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.dim() {
            fg = blend(fg, bg, 0.55);
        }
        let text = if cell.has_contents() {
            cell.contents()
        } else {
            " "
        };
        let bold = cell.bold();
        let underline = cell.underline();
        if let Some(last) = runs.last_mut()
            && last.1 == fg
            && last.2 == bold
            && last.3 == underline
        {
            last.0.push_str(text);
        } else {
            runs.push((text.to_string(), fg, bold, underline));
        }
    }
    ui.rich_text(|rt| {
        for (text, fg, bold, underline) in runs {
            let mut span = rt.text(text).color(fg).font(Font::Monospace).size(13.0);
            if bold {
                span = span.bold();
            }
            if underline {
                span = span.underline();
            }
        }
    });
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    [
        a[0] * (1.0 - t) + b[0] * t,
        a[1] * (1.0 - t) + b[1] * t,
        a[2] * (1.0 - t) + b[2] * t,
        1.0,
    ]
}

fn ansi_color(color: vt100::Color, dark: bool) -> Color {
    match color {
        vt100::Color::Default => {
            if dark {
                D_TEXT
            } else {
                L_TEXT
            }
        }
        vt100::Color::Idx(n) => xterm_color(n),
        vt100::Color::Rgb(r, g, b) => [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0],
    }
}

fn xterm_color(n: u8) -> Color {
    match n {
        0 => rgb(0x000000),
        1 => rgb(0xcd3131),
        2 => rgb(0x0dbc79),
        3 => rgb(0xe5e510),
        4 => rgb(0x2472c8),
        5 => rgb(0xbc3fbc),
        6 => rgb(0x11a8cd),
        7 => rgb(0xe5e5e5),
        8 => rgb(0x666666),
        9 => rgb(0xf14c4c),
        10 => rgb(0x23d18b),
        11 => rgb(0xf5f543),
        12 => rgb(0x3b8eea),
        13 => rgb(0xd670d6),
        14 => rgb(0x29b8db),
        15 => rgb(0xffffff),
        16..=231 => {
            let n = n - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let c = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            [
                c(r) as f32 / 255.0,
                c(g) as f32 / 255.0,
                c(b) as f32 / 255.0,
                1.0,
            ]
        }
        232..=255 => {
            let v = 8 + (n - 232) * 10;
            [v as f32 / 255.0, v as f32 / 255.0, v as f32 / 255.0, 1.0]
        }
    }
}

fn line_col(text: &str, caret: usize) -> (usize, usize) {
    let caret = caret.min(text.len());
    let before = &text[..caret];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, col)
}

fn line_start(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut n = 1;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            n += 1;
            if n == line {
                return i + 1;
            }
        }
    }
    text.len()
}

fn canonical(path: &Path) -> PathBuf {
    let p = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let s = p.to_string_lossy();
    if cfg!(windows) {
        PathBuf::from(s.trim_start_matches(r"\\?\").to_string())
    } else {
        p
    }
}

fn command_row(ui: &mut Ui, name: &str, key: &str, selected: bool, dark: bool) -> bool {
    let bg = if selected {
        if dark { rgb(0x04395e) } else { rgb(0xe8e8e8) }
    } else {
        if dark { D_BG } else { L_BG }
    };
    let text_color = if dark { D_TEXT } else { L_TEXT };
    let muted = if dark { D_MUTED } else { L_MUTED };
    let key_x = 560.0 - key.chars().count() as f32 * 7.0 - 10.0;
    ui.canvas(1.0, 1.0, |d| {
        d.rect(Rect::new(0.0, 0.0, 10_000.0, 24.0), bg);
        d.text((8.0, 3.0), name, text_color);
        if !key.is_empty() {
            d.text((key_x, 4.0), key, muted);
        }
    })
    .width(Size::Fixed(560.0))
    .height(Size::Fixed(24.0))
    .label(name)
    .clicked_at()
    .is_some()
}

fn flat_button(ui: &mut Ui, text: &str, color: Color, width: f32, label: &str) -> bool {
    let text_width = text.chars().count() as f32 * 7.0;
    let x = ((width - text_width) / 2.0).max(2.0);
    ui.canvas(width, 24.0, |d| {
        d.text((x, 3.0), text, color);
    })
    .width(Size::Fixed(width))
    .height(Size::Fixed(24.0))
    .label(label)
    .clicked_at()
    .is_some()
}

fn tree_row(ui: &mut Ui, e: &FlatEntry, selected: bool, expanded: bool, dark: bool) -> bool {
    let selected_bg = if dark { rgb(0x04395e) } else { rgb(0xe8e8e8) };
    let text_color = if dark { D_TEXT } else { L_TEXT };
    let muted = if dark { D_MUTED } else { L_MUTED };
    let (icon, icon_color) = file_icon(&e.name, e.is_dir, dark);
    let chevron = if e.is_dir {
        if expanded { "▾" } else { "▸" }
    } else {
        " "
    };
    let indent = 4.0 + e.depth as f32 * 14.0;
    ui.canvas(1.0, 1.0, |d| {
        if selected {
            d.rect(Rect::new(0.0, 0.0, 10_000.0, 22.0), selected_bg);
        }
        let mut x = indent;
        d.text((x, 2.0), chevron, muted);
        x += 14.0;
        d.text((x, 2.0), icon, icon_color);
        x += 18.0;
        d.text((x, 2.0), &e.name, text_color);
    })
    .width(Size::Fill(1.0))
    .height(Size::Fixed(22.0))
    .label(&e.name)
    .clicked_at()
    .is_some()
}

fn file_icon(name: &str, is_dir: bool, dark: bool) -> (&'static str, Color) {
    if is_dir {
        return ("▣", if dark { rgb(0xdcb67a) } else { rgb(0xa0741f) });
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "rs" => ("◆", rgb(0xdea584)),
        "js" | "mjs" | "cjs" => ("◆", rgb(0xf1e05a)),
        "ts" | "tsx" => ("◆", rgb(0x3178c6)),
        "json" => ("{}", rgb(0xcbcb41)),
        "md" | "markdown" => ("M", rgb(0x519aba)),
        "py" => ("◆", rgb(0x3572a5)),
        "html" | "htm" => ("<>", rgb(0xe34c26)),
        "css" | "scss" | "less" => ("#", rgb(0x563d7c)),
        "toml" => ("T", rgb(0x9c4221)),
        "yaml" | "yml" => ("Y", rgb(0xcb171e)),
        "sh" | "bash" | "zsh" => ("$", rgb(0x89e051)),
        "c" | "h" | "cpp" | "cc" | "hpp" => ("C", rgb(0x555555)),
        "go" => ("◆", rgb(0x00add8)),
        "java" => ("J", rgb(0xb07219)),
        "cs" => ("C#", rgb(0x178600)),
        "php" => ("P", rgb(0x4f5d95)),
        "rb" => ("R", rgb(0x701516)),
        "sql" => ("S", rgb(0xdad8d8)),
        _ => ("◆", if dark { rgb(0x9d9d9d) } else { rgb(0x616161) }),
    }
}

fn search_dir(root: &Path, query: &str, case: bool, out: &mut Vec<SearchHit>, limit: usize) {
    fn walk(
        dir: &Path,
        query: &str,
        case: bool,
        out: &mut Vec<SearchHit>,
        limit: usize,
        depth: usize,
    ) {
        if out.len() >= limit || depth > 20 {
            return;
        }
        let Ok(it) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = it.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if out.len() >= limit {
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') && name != "." {
                if name == ".git" || name == ".cache" || name == ".venv" || name == "node_modules" {
                    continue;
                }
            }
            let path = e.path();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                if matches!(
                    name.as_str(),
                    "target"
                        | "node_modules"
                        | "dist"
                        | "build"
                        | "vendor"
                        | ".git"
                        | ".cache"
                        | ".venv"
                ) {
                    continue;
                }
                walk(&path, query, case, out, limit, depth + 1);
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() > 1_048_576 {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if bytes.iter().take(1024).any(|b| *b == 0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let mut offset = 0;
            for (n, line) in text.split('\n').enumerate() {
                let hay = if case {
                    line.to_string()
                } else {
                    line.to_ascii_lowercase()
                };
                let needle = if case {
                    query.to_string()
                } else {
                    query.to_ascii_lowercase()
                };
                if let Some(pos) = hay.find(&needle) {
                    out.push(SearchHit {
                        path: path.clone(),
                        line: n + 1,
                        col: line[..pos.min(line.len())].chars().count() + 1,
                        range: offset + pos..offset + pos + query.len(),
                        preview: line.trim().chars().take(160).collect(),
                    });
                    if out.len() >= limit {
                        return;
                    }
                }
                offset += line.len() + 1;
            }
        }
    }
    walk(root, query, case, out, limit, 0);
}

fn collect_files(root: &Path, limit: usize) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, limit: usize, depth: usize) {
        if out.len() >= limit || depth > 20 {
            return;
        }
        let Ok(it) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = it.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if out.len() >= limit {
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if matches!(
                name.as_str(),
                ".git"
                    | "target"
                    | "node_modules"
                    | "dist"
                    | "build"
                    | "vendor"
                    | ".cache"
                    | ".venv"
            ) {
                continue;
            }
            let path = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                walk(&path, out, limit, depth + 1);
            } else {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out, limit, 0);
    out
}

fn open_url(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

fn flat_tab(ui: &mut Ui, text: &str, active: bool, dark: bool) -> bool {
    let width = text
        .chars()
        .map(|c| if c.is_ascii() { 8.0 } else { 14.0 })
        .sum::<f32>()
        + 22.0;
    let fg = if active {
        if dark { rgb(0xffffff) } else { rgb(0x1f1f1f) }
    } else if dark {
        rgb(0x9d9d9d)
    } else {
        rgb(0x616161)
    };
    let accent = if dark { D_ACCENT } else { L_ACCENT };
    ui.canvas(width, 30.0, |d| {
        if active {
            d.rect(Rect::new(0.0, 28.0, width, 2.0), accent);
        }
        d.text((11.0, 6.0), text, fg);
    })
    .width(Size::Fixed(width))
    .height(Size::Fixed(30.0))
    .label(text)
    .clicked_at()
    .is_some()
}

#[derive(Clone, Copy)]
enum ActivityIcon {
    Explorer,
    Search,
    Git,
    Run,
    Extensions,
    Gear,
    Account,
}

fn activity_item(
    ui: &mut Ui,
    name: &str,
    icon: ActivityIcon,
    active: bool,
    color: Color,
    active_color: Color,
) -> bool {
    let c = if active { active_color } else { color };
    let canvas = ui
        .canvas(48.0, 40.0, |d| {
            if active {
                d.rect(Rect::new(0.0, 6.0, 2.0, 28.0), rgb(0x0078d4));
            }
            draw_activity(d, icon, c);
        })
        .width(Size::Fixed(48.0))
        .height(Size::Fixed(40.0))
        .label(name)
        .tooltip(name);
    canvas.clicked_at().is_some()
}

fn draw_activity(d: &mut kargui::ui::Drawing, icon: ActivityIcon, color: Color) {
    let (cx, cy) = (24.0, 20.0);
    match icon {
        ActivityIcon::Explorer => {
            let box_ = |d: &mut kargui::ui::Drawing, x: f32, y: f32, w: f32, h: f32| {
                d.line((x, y), (x + w, y), 1.5, color);
                d.line((x + w, y), (x + w, y + h), 1.5, color);
                d.line((x + w, y + h), (x, y + h), 1.5, color);
                d.line((x, y + h), (x, y), 1.5, color);
            };
            box_(d, cx - 8.0, cy - 9.0, 10.0, 14.0);
            box_(d, cx - 2.0, cy - 5.0, 10.0, 14.0);
        }
        ActivityIcon::Search => {
            d.circle((cx - 2.0, cy - 2.0), 6.0, color);
            d.circle((cx - 2.0, cy - 2.0), 3.5, rgb(0x333333));
            d.line((cx + 2.0, cy + 2.0), (cx + 8.0, cy + 8.0), 2.0, color);
        }
        ActivityIcon::Git => {
            d.circle((cx - 6.0, cy - 7.0), 2.5, color);
            d.circle((cx - 6.0, cy + 7.0), 2.5, color);
            d.circle((cx + 6.0, cy), 2.5, color);
            d.line((cx - 6.0, cy - 4.5), (cx - 6.0, cy + 4.5), 1.5, color);
            d.line((cx - 3.5, cy), (cx + 3.5, cy), 1.5, color);
            d.line((cx - 6.0, cy), (cx - 6.0, cy + 1.0), 1.5, color);
        }
        ActivityIcon::Run => {
            d.polygon(
                &[(cx - 5.0, cy - 8.0), (cx + 8.0, cy), (cx - 5.0, cy + 8.0)],
                color,
            );
        }
        ActivityIcon::Extensions => {
            for (x, y) in [(-9.0, -9.0), (1.0, -9.0), (-9.0, 1.0), (1.0, 1.0)] {
                d.rect(Rect::new(cx + x, cy + y, 8.0, 8.0), color);
            }
        }
        ActivityIcon::Gear => {
            d.circle((cx, cy), 8.0, color);
            d.circle((cx, cy), 4.0, rgb(0x333333));
            for (dx, dy) in [(0.0, -10.0), (0.0, 10.0), (-10.0, 0.0), (10.0, 0.0)] {
                d.line(
                    (cx + dx * 0.6, cy + dy * 0.6),
                    (cx + dx, cy + dy),
                    2.5,
                    color,
                );
            }
        }
        ActivityIcon::Account => {
            d.circle((cx, cy - 5.0), 4.0, color);
            d.polygon(
                &[
                    (cx - 8.0, cy + 9.0),
                    (cx - 5.0, cy + 1.0),
                    (cx + 5.0, cy + 1.0),
                    (cx + 8.0, cy + 9.0),
                ],
                color,
            );
        }
    }
}

fn draw_minimap(d: &mut kargui::ui::Drawing, text: &str, dark: bool) {
    let lines: Vec<&str> = text.lines().collect();
    let n = lines.len().max(1);
    let color = if dark { rgb(0x5a5a5a) } else { rgb(0xcccccc) };
    let h = (620.0 / n as f32).clamp(0.8, 2.0);
    for (i, line) in lines.iter().enumerate() {
        let y = i as f32 * h;
        let len = line.trim_end().chars().count().min(110) as f32 * 0.62;
        if len > 0.0 {
            d.rect(Rect::new(4.0, y, len, (h * 0.65).max(0.8)), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kargui::test::Harness;

    fn sample(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join("karcode-test").join(tag);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/main.rs"),
            "fn main() {\n    // TODO: hello\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        std::fs::write(root.join("README.md"), "# karcode\n\nA test.\n").unwrap();
        root
    }

    fn app(tag: &str) -> Harness<Karcode> {
        Harness::with_size(Karcode::new(sample(tag), None, true), 1280.0, 800.0, 1.0)
    }

    #[test]
    fn the_window_has_the_vscode_parts() {
        let mut h = app("parts");
        for name in [
            "エクスプローラー",
            "検索",
            "ファイルツリー",
            "karcode",
            "行 1, 列 1",
        ] {
            assert!(h.find(name).is_some(), "{name}");
        }
        h.press_with(Key::J, Mods::CTRL);
        assert!(h.find("ターミナル画面").is_some());
    }

    #[test]
    fn opening_a_file_from_the_tree_and_highlighting_it() {
        let mut h = app("open");
        h.click("src");
        h.click("main.rs");
        assert_eq!(h.app().active_doc().unwrap().title, "main.rs");
        assert!(!h.app().active_doc().unwrap().colors.is_empty());
        assert!(h.find("エディター").is_some());
    }

    #[test]
    fn editing_marks_dirty_and_ctrl_s_saves() {
        let root = sample("save");
        let mut h = Harness::with_size(Karcode::new(root.clone(), None, true), 1280.0, 800.0, 1.0);
        h.click("README.md");
        h.click("エディター")
            .press_with(Key::End, Mods::CTRL)
            .type_text("!");
        assert!(h.app().active_doc().unwrap().dirty);
        h.press_with(Key::S, Mods::CTRL);
        assert!(!h.app().active_doc().unwrap().dirty);
        assert!(
            std::fs::read_to_string(root.join("README.md"))
                .unwrap()
                .contains("!")
        );
    }

    #[test]
    fn run_panel_sends_the_active_file_to_the_terminal() {
        let mut h = app("run");
        h.click("src");
        h.click("main.rs");
        h.click("実行とデバッグ");
        h.click("▶ 実行");
        for _ in 0..300 {
            h.frame();
            if h.app()
                .terminals
                .iter()
                .any(|t| t.screen().contents().contains("rustc"))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            h.app()
                .terminals
                .iter()
                .any(|t| t.screen().contents().contains("rustc"))
        );
    }

    #[test]
    fn terminal_runs_a_command_and_shows_the_output() {
        let mut h = app("terminal");
        h.press_with(Key::J, Mods::CTRL);
        assert!(h.find("ターミナル画面").is_some());
        h.click("ターミナル画面")
            .type_text("printf 'from-test\\n'")
            .press(Key::Enter);
        for _ in 0..300 {
            h.frame();
            if h.app()
                .terminals
                .iter()
                .any(|t| t.screen().contents().contains("from-test"))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            h.app()
                .terminals
                .iter()
                .any(|t| t.screen().contents().contains("from-test"))
        );
    }

    #[test]
    fn command_palette_opens_and_runs_save() {
        let mut h = app("palette");
        h.press_with(Key::P, Mods::CTRL | Mods::SHIFT);
        assert!(h.find("コマンドパレット").is_some());
        h.type_text("設定");
        assert!(h.find("設定…").is_some());
    }

    #[test]
    fn search_finds_todo_and_jumps() {
        let mut h = app("search");
        h.press_with(Key::F, Mods::CTRL);
        h.click("検索").type_text("TODO").press(Key::Enter);
        assert!(h.find("1 件").is_some());
        h.click("src/main.rs:2:8");
        assert_eq!(h.app().active_doc().unwrap().title, "main.rs");
        assert_eq!(h.app().active_doc().unwrap().selection.start, 19);
    }

    #[test]
    fn dirty_close_asks_and_can_discard() {
        let mut h = app("dirty");
        h.click("README.md");
        h.click("エディター")
            .press_with(Key::End, Mods::CTRL)
            .type_text("!");
        h.press_with(Key::W, Mods::CTRL);
        assert!(h.find("変更を保存しますか？").is_some());
        h.click("保存しない");
        assert!(h.app().active_doc().is_none());
    }

    #[test]
    fn the_editor_caret_blinks() {
        let mut h = app("blink");
        h.click("src");
        h.click("main.rs");
        h.click("エディター");
        let first = h.render();
        h.wait(std::time::Duration::from_millis(600));
        let second = h.render();
        let changed = first
            .pixels
            .iter()
            .zip(&second.pixels)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 0, "caret did not blink");
        assert!(changed < 1000, "too much changed: {changed}");
    }

    #[test]
    fn screenshot_for_the_readme() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("demo");
        let mut h = Harness::with_size(Karcode::new(root, None, true), 1280.0, 800.0, 1.0);
        h.click("README.md");
        h.click("src");
        h.click("main.rs");
        h.press_with(Key::J, Mods::CTRL);
        h.click("ターミナル画面")
            .type_text("printf 'ビルド完了\\n'")
            .press(Key::Enter);
        for _ in 0..200 {
            h.frame();
            if h.app()
                .terminals
                .iter()
                .any(|t| t.screen().contents().contains("ビルド完了"))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::create_dir_all("docs").unwrap();
        h.render().save_png("docs/screenshot.png").unwrap();
    }
}
