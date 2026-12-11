//! The editor: what the owner is doing to the picture, driven by input and
//! answering with effects the app carries out (pickers, clipboard, new
//! drops). No window or GPU here, so it can be tested.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    doc::{
        Doc, Layer, LayerKind,
        history::{History, Step},
        image::{Image, Rect},
        mask::Mask,
    },
    io::{
        clip::PasteError,
        saver::Job,
        store::{Claim, Id, Recent, Store},
    },
    tools::{
        colour,
        colour::{hsv_to_rgb, rgb_to_hsv, wheel_at},
        lasso::lasso,
        paint::{BrushOpts, PaintMode, Stroke},
        text::{Fonts, TextSpec},
        transform,
        wand::{WandOpts, remove_background, wand},
    },
    ui::layout::Tool,
    view::View,
};

/// Undo memory.
pub const HISTORY_BYTES: usize = 768 * 1024 * 1024;
/// Kept pictures are saved this long after the last change.
pub const SAVE_AFTER: Duration = Duration::from_secs(2);
/// How long a note shows.
pub const NOTE_FOR: Duration = Duration::from_secs(3);
/// Said when an edit would make a layer or the picture too big.
pub const TOO_BIG: &str =
    "That would make it too big (largest is 16384 × 16384, 100 million pixels).";

/// Whether a layer or picture of this size is allowed.
fn fits(s: (u32, u32)) -> bool {
    crate::io::load::fits(s.0, s.1)
}

/// A new picture's size.
pub const NEW_SIZE: (u32, u32) = (1200, 800);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable key, lower case.
    Char(char),
    Delete,
    Backspace,
    Enter,
    Escape,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Middle,
    Secondary,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Down {
        at: (f32, f32),
        button: Button,
        mods: Mods,
    },
    Move {
        at: (f32, f32),
    },
    Up {
        at: (f32, f32),
        button: Button,
    },
    /// `pixels`: a touchpad (fine) rather than wheel notches.
    Scroll {
        at: (f32, f32),
        delta: (f32, f32),
        pixels: bool,
        mods: Mods,
    },
    Key {
        key: Key,
        mods: Mods,
        down: bool,
    },
    /// Typed characters (for text and names).
    Text(String),
    Resize((f32, f32)),
}

/// Things the app does for the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Start another Safyre Image with these arguments (a new drop).
    Spawn(Vec<String>),
    /// Ask the Open picker; answer with [`Editor::opened`].
    PickOpen {
        as_layer: bool,
    },
    /// Ask the Save picker; answer with [`Editor::saved_png_to`] or
    /// [`Editor::exported_jpeg_to`] after writing.
    PickSave {
        png: bool,
        name: String,
        folder: Option<PathBuf>,
    },
    /// Write `bytes` to `path` (a save to a known place).
    Write {
        path: PathBuf,
        bytes: Vec<u8>,
    },
    /// Read the clipboard; answer with [`Editor::pasted`].
    Paste {
        as_new: bool,
    },
    CopyImage(Image),
    /// Keep the picture now, then call [`Editor::close_picture`]: back to
    /// the gallery of kept pictures.
    ToGallery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PicAction {
    New,
    Open,
    AddLayer,
    PasteNew,
    SavePng,
    ExportJpeg,
    PictureSize,
    Undo,
    Redo,
    Gallery,
}

impl PicAction {
    pub const MENU: [PicAction; 10] = [
        PicAction::Gallery,
        PicAction::New,
        PicAction::Open,
        PicAction::AddLayer,
        PicAction::PasteNew,
        PicAction::SavePng,
        PicAction::ExportJpeg,
        PicAction::PictureSize,
        PicAction::Undo,
        PicAction::Redo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PicAction::New => "New…",
            PicAction::PictureSize => "Picture size…",
            PicAction::Gallery => "Back to gallery",
            PicAction::Open => "Open…",
            PicAction::AddLayer => "Add as layer…",
            PicAction::PasteNew => "Paste as new",
            PicAction::SavePng => "Save PNG…",
            PicAction::ExportJpeg => "Export JPEG…",
            PicAction::Undo => "Undo",
            PicAction::Redo => "Redo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerAction {
    Copy,
    Paste,
    Duplicate,
    MergeDown,
    Hide,
    Rename,
    EditText,
    Delete,
}

impl LayerAction {
    /// (Edit text shows for text layers only.)
    pub const MENU: [LayerAction; 8] = [
        LayerAction::Copy,
        LayerAction::Paste,
        LayerAction::Duplicate,
        LayerAction::MergeDown,
        LayerAction::Hide,
        LayerAction::Rename,
        LayerAction::EditText,
        LayerAction::Delete,
    ];
}

/// Which colour a swatch pill sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColourFor {
    Brush,
    Tint,
    Text,
}

/// The settings in tool pills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    WandTolerance,
    WandSmooth,
    RemoveBackground,
    DeleteSelection,
    CutToLayer,
    CopySelection,
    SelectNone,
    Size,
    Hardness,
    Opacity,
    Colour(ColourFor),
    Strength,
    RemoveTint,
    EditText,
    LayerX,
    LayerY,
    DialogWidth,
    DialogHeight,
    DialogLock,
    DialogCreate,
    DialogScale,
    DialogCanvas,
    DialogCancel,
    Hue,
    Saturation,
    Brightness,
    Apply,
    Font,
    TextSize,
    Bold,
    Italic,
    WholePicture,
    RotateLeft,
    RotateRight,
    FlipH,
    FlipV,
    Angle,
    Width,
    Height,
    LockAspect,
    Resize,
    Crop,
    CanvasSize,
}

/// What a click landed on (topmost first in the scene).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Tool(Tool),
    PictureBead,
    Picture(PicAction),
    Layer(usize),
    LayerPlus,
    LayerUp,
    LayerDown,
    LayerMenu(usize, LayerAction),
    Control(Control),
    /// The colour wheel, centred here (logical px).
    Wheel(ColourFor, i32, i32),
    /// The dark-to-bright strip: its left end and width (logical px).
    Shade(ColourFor, i32, i32),
    /// The font list's search line.
    FontSearch,
    /// A font in the list (index into the families).
    FontPick(usize),
    Start(PicAction),
    Recent(usize),
    Forget(usize),
    /// Inside a pill or menu but on nothing: keeps clicks off the picture.
    Backing,
}

/// The shortcut keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Tool(Tool),
    Copy,
    Cut,
    Paste,
    DeleteSelection,
    CutToLayer,
    MergeDown,
    Undo,
    Redo,
    SavePng,
    Picture(PicAction),
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    SelectNone,
}

/// The command a key press means, if any.
pub fn shortcut(key: &Key, m: Mods) -> Option<Command> {
    use Command as C;
    Some(match (key, m.ctrl, m.shift) {
        (Key::Char('z'), true, false) => C::Undo,
        (Key::Char('z'), true, true) => C::Redo,
        (Key::Char('y'), true, false) => C::Redo,
        (Key::Char('c'), true, _) => C::Copy,
        (Key::Char('x'), true, _) => C::Cut,
        (Key::Char('v'), true, _) => C::Paste,
        (Key::Char('j'), true, _) => C::CutToLayer,
        (Key::Char('e'), true, _) => C::MergeDown,
        (Key::Char('s'), true, _) => C::SavePng,
        (Key::Char('o'), true, _) => C::Picture(PicAction::Open),
        (Key::Char('n'), true, _) => C::Picture(PicAction::New),
        (Key::Char('d'), true, _) => C::SelectNone,
        (Key::Delete | Key::Backspace, false, _) => C::DeleteSelection,
        (Key::Char('v'), false, _) => C::Tool(Tool::Select),
        (Key::Char('w'), false, _) => C::Tool(Tool::Wand),
        (Key::Char('l'), false, _) => C::Tool(Tool::Lasso),
        (Key::Char('b'), false, _) => C::Tool(Tool::Brush),
        (Key::Char('e'), false, _) => C::Tool(Tool::Eraser),
        (Key::Char('t'), false, _) => C::Tool(Tool::Text),
        (Key::Char('r'), false, _) => C::Tool(Tool::Recolour),
        (Key::Char('+' | '='), false, _) => C::ZoomIn,
        (Key::Char('-'), false, _) => C::ZoomOut,
        (Key::Char('0'), false, _) => C::Fit,
        (Key::Char('1'), false, _) => C::Actual,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum SaveTarget {
    Ask {
        name: String,
        folder: Option<PathBuf>,
    },
    To(PathBuf),
}

/// The colour wheel's radius (logical px).
pub const WHEEL_R: f32 = 56.0;
/// The dark-to-bright strip's width (logical px).
pub const SHADE_W: f32 = 112.0;
/// Fonts shown at once in the font list.
pub const FONT_ROWS: usize = 10;
/// How near (screen px) a layer's edge a press grabs it for resizing.
pub const GRAB: f32 = 8.0;

/// What a press-and-drag is doing.
enum Gesture {
    None,
    Stroke {
        stroke: Stroke,
        mode: PaintMode,
        /// The layer's id (positions can change).
        layer: u64,
        before: Arc<Image>,
    },
    Lasso {
        points: Vec<(f32, f32)>,
        add: bool,
    },
    MoveLayer {
        from: (f32, f32),
        start: (i32, i32),
        layer: u64,
        before: Vec<Layer>,
    },
    Pan {
        last: (f32, f32),
    },
    Crop {
        from: (f32, f32),
        to: (f32, f32),
    },
    LayerDrag {
        from: usize,
        y: f32,
    },
    Wheel {
        which: ColourFor,
        centre: (f32, f32),
    },
    Shade {
        which: ColourFor,
        x0: f32,
        w: f32,
    },
    /// Dragging a layer's corner (both of `handle` non-zero) or edge.
    Resize {
        layer: u64,
        /// -1 left/top, 1 right/bottom, 0 not that way.
        handle: (i8, i8),
        /// Where the layer was: x, y, w, h (picture px).
        start: [f32; 4],
        /// Where it would be now.
        rect: [f32; 4],
    },
    Number {
        control: Control,
        last_x: f32,
        /// Dragged (rather than clicked).
        moved: bool,
    },
}

/// A recolour being tried out, not yet applied.
struct Recolouring {
    layer: usize,
    rect: Rect,
    before: Image,
}

/// What the size box is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeFor {
    /// A new blank picture.
    New,
    /// The open picture: scaled, or its canvas changed.
    Picture,
}

/// The size box: a new picture's size, or the open picture's new size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeBox {
    pub kind: SizeFor,
    pub w: u32,
    pub h: u32,
    pub lock: bool,
}

/// The font list: what's searched for, and the first match shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontSearch {
    pub query: String,
    pub first: usize,
}

/// Text being typed into a text layer.
struct Typing {
    layer: usize,
    before: Vec<Layer>,
    /// The placeholder is still there: the first key replaces it.
    fresh: bool,
}

pub struct Editor {
    pub doc: Option<Doc>,
    pub id: Option<Id>,
    pub origin: Option<PathBuf>,
    png_to: Option<PathBuf>,
    pub view: Option<View>,
    pub win: (f32, f32),
    /// None: no tool (after Escape); the picture only pans.
    pub tool: Option<Tool>,
    /// The chosen tool's pill is showing.
    pub tool_open: bool,
    pub wand: WandOpts,
    pub brush: BrushOpts,
    pub eraser: BrushOpts,
    pub tint: [u8; 3],
    pub strength: f32,
    pub hue: f32,
    pub sat: f32,
    pub bright: f32,
    pub text: TextSpec,
    pub whole: bool,
    pub angle: f32,
    pub size_to: (u32, u32),
    pub lock: bool,
    history: History,
    /// Changed layer areas (layer pixels) not yet sent to the screen.
    pub dirty: Vec<(u64, Rect)>,
    pub mask_changed: bool,
    /// Bumped when a layer's pixels change (for its bead's thumbnail).
    pub versions: HashMap<u64, u64>,
    changed_at: Option<Instant>,
    pub note: Option<(String, Instant)>,
    gesture: Gesture,
    recolouring: Option<Recolouring>,
    typing: Option<Typing>,
    pub renaming: Option<(usize, String)>,
    pub pointer: (f32, f32),
    pub space: bool,
    pub menu: Option<Target>,
    /// The colour wheel is showing for this colour.
    pub picker: Option<ColourFor>,
    /// The wheel's colour (hue and saturation kept even at black).
    pub hsv: [f32; 3],
    pub font_search: Option<FontSearch>,
    /// A number being typed in: which, and the digits so far.
    pub entering: Option<(Control, String)>,
    pub size_box: Option<SizeBox>,
    /// When and where the last press on the picture was (double clicks).
    last_press: Option<(Instant, (f32, f32))>,
    /// The last change was a tint (so it can be taken off).
    last_tint: bool,
    pub layer_first: usize,
    pub hover: Option<Target>,
    pub crop_rect: Option<Rect>,
    fonts: Option<Fonts>,
    pub families: Vec<String>,
    pub store: Store,
    pub recent: Vec<Recent>,
    /// This drop holds the open kept picture.
    claim: Option<Claim>,
}

impl Editor {
    pub fn new(store: Store) -> Editor {
        let recent = store.recent();
        Editor {
            doc: None,
            id: None,
            origin: None,
            png_to: None,
            view: None,
            win: (960.0, 680.0),
            tool: Some(Tool::Select),
            tool_open: true,
            wand: WandOpts::default(),
            brush: BrushOpts::default(),
            eraser: BrushOpts {
                size: 24.0,
                ..BrushOpts::default()
            },
            tint: [138, 43, 226],
            strength: 0.8,
            hue: 0.0,
            sat: 0.0,
            bright: 0.0,
            text: TextSpec {
                text: String::new(),
                family: "Inter".into(),
                size: 48.0,
                colour: [17, 17, 17, 255],
                bold: false,
                italic: false,
            },
            whole: false,
            angle: 15.0,
            size_to: (0, 0),
            lock: true,
            history: History::new(HISTORY_BYTES),
            dirty: Vec::new(),
            mask_changed: false,
            versions: HashMap::new(),
            changed_at: None,
            note: None,
            gesture: Gesture::None,
            recolouring: None,
            typing: None,
            renaming: None,
            pointer: (0.0, 0.0),
            space: false,
            menu: None,
            picker: None,
            hsv: [0.0, 0.0, 0.0],
            font_search: None,
            entering: None,
            size_box: None,
            last_press: None,
            last_tint: false,
            layer_first: 0,
            hover: None,
            crop_rect: None,
            fonts: None,
            families: Vec::new(),
            store,
            recent,
            claim: None,
        }
    }

    // ---- Pictures in and out -------------------------------------------

    fn start(&mut self, doc: Doc, origin: Option<PathBuf>) {
        // Whatever was under way belonged to the old picture.
        self.gesture = Gesture::None;
        self.typing = None;
        self.recolouring = None;
        self.renaming = None;
        self.menu = None;
        self.picker = None;
        self.font_search = None;
        self.entering = None;
        self.size_box = None;
        self.last_tint = false;
        self.crop_rect = None;
        self.size_to = (doc.w, doc.h);
        self.doc = Some(doc);
        let id = self.store.create(origin.as_deref());
        self.claim = self.store.claim(&id).ok();
        self.id = Some(id);
        self.origin = origin;
        self.png_to = None;
        self.view = None;
        self.history = History::new(HISTORY_BYTES);
        self.mask_changed = true;
        self.changed();
    }

    /// Show `img` as a new picture here.
    pub fn open_image(&mut self, img: Image, origin: Option<PathBuf>) {
        let name = origin
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Picture".into());
        self.start(Doc::from_image(img, &name), origin);
    }

    /// Carry on with kept picture `id`.
    pub fn open_kept(&mut self, id: Id) -> std::io::Result<()> {
        let claim = self
            .store
            .claim(&id)
            .map_err(|_| std::io::Error::other("it's open in another drop"))?;
        let (doc, origin) = self.store.load(&id)?;
        self.claim = Some(claim);
        self.gesture = Gesture::None;
        self.typing = None;
        self.recolouring = None;
        self.last_tint = false;
        self.size_to = (doc.w, doc.h);
        self.doc = Some(doc);
        self.id = Some(id);
        self.origin = origin;
        self.view = None;
        self.mask_changed = true;
        Ok(())
    }

    pub fn new_picture(&mut self) {
        self.new_picture_sized(NEW_SIZE);
    }

    pub fn new_picture_sized(&mut self, (w, h): (u32, u32)) {
        self.start(Doc::new(w.max(1), h.max(1)), None);
    }

    /// Put the picture away (it was kept just before) and show the gallery
    /// of kept pictures.
    pub fn close_picture(&mut self) {
        self.finish_pending();
        self.doc = None;
        self.id = None;
        self.claim = None;
        self.origin = None;
        self.png_to = None;
        self.view = None;
        self.gesture = Gesture::None;
        self.menu = None;
        self.picker = None;
        self.font_search = None;
        self.entering = None;
        self.size_box = None;
        self.renaming = None;
        self.crop_rect = None;
        self.changed_at = None;
        self.history = History::new(HISTORY_BYTES);
        self.dirty.clear();
        self.recent = self.store.recent();
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.note = Some((text.into(), Instant::now()));
    }

    /// Something changed: keep it soon.
    fn changed(&mut self) {
        self.changed_at = Some(Instant::now());
    }

    fn touched(&mut self, layer: usize, r: Option<Rect>) {
        let Some(doc) = &self.doc else { return };
        let Some(l) = doc.layers.get(layer) else {
            return;
        };
        let r = r.unwrap_or(l.image.bounds());
        self.dirty.push((l.id, r));
        *self.versions.entry(l.id).or_default() += 1;
        self.changed();
    }

    fn touched_all(&mut self) {
        let n = self.doc.as_ref().map_or(0, |d| d.layers.len());
        for i in 0..n {
            self.touched(i, None);
        }
        self.mask_changed = true;
    }

    /// The kept copy is due: the save to make, when it is. Layer pixels are
    /// shared, so this copy is cheap.
    pub fn due_save(&mut self, force: bool) -> Option<Job> {
        let at = self.changed_at?;
        if !force && (at.elapsed() < SAVE_AFTER || !matches!(self.gesture, Gesture::None)) {
            return None;
        }
        self.changed_at = None;
        let doc = self.doc.clone()?;
        let versions = doc
            .layers
            .iter()
            .map(|l| (l.id, self.versions.get(&l.id).copied().unwrap_or(0)))
            .collect();
        Some(Job {
            id: self.id.clone()?,
            doc,
            origin: self.origin.clone(),
            versions,
        })
    }

    pub fn opened(&mut self, paths: Vec<PathBuf>, as_layer: bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        for p in paths {
            if as_layer && self.doc.is_some() {
                match crate::io::load::open(&p) {
                    Ok(img) => {
                        let name = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Layer".into());
                        self.add_image_layer(img, &name);
                    }
                    Err(e) => self.say(e.to_string()),
                }
            } else if self.doc.is_none() {
                match crate::io::load::open(&p) {
                    Ok(img) => self.open_image(img, Some(p)),
                    Err(e) => self.say(e.to_string()),
                }
            } else {
                fx.push(Effect::Spawn(vec![p.to_string_lossy().into_owned()]));
            }
        }
        fx
    }

    /// A picture added on top, centred on the picture.
    fn add_image_layer(&mut self, img: Image, name: &str) {
        let Some(doc) = &mut self.doc else { return };
        let before = (doc.layers.clone(), doc.current, (doc.w, doc.h));
        let mut l = Layer::raster(name, img);
        l.x = (doc.w as i32 - l.image.w as i32) / 2;
        l.y = (doc.h as i32 - l.image.h as i32) / 2;
        doc.current = doc.layers.len() - 1;
        let i = doc.add_layer(l);
        self.record_layers(before);
        self.touched(i, None);
    }

    pub fn pasted(&mut self, r: Result<Image, PasteError>, as_new: bool) -> Vec<Effect> {
        match r {
            Ok(_) if as_new && self.doc.is_some() => {
                return vec![Effect::Spawn(vec!["--paste".into()])];
            }
            Ok(img) if as_new || self.doc.is_none() => self.open_image(img, None),
            Ok(img) => self.add_image_layer(img, "Pasted"),
            Err(e) => self.say(e.to_string()),
        }
        vec![]
    }

    pub fn save_png_target(&self) -> SaveTarget {
        if let Some(p) = &self.png_to {
            return SaveTarget::To(p.clone());
        }
        let stem = self
            .origin
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        SaveTarget::Ask {
            name: format!("{stem}.png"),
            folder: self
                .origin
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf),
        }
    }

    pub fn saved_png_to(&mut self, p: PathBuf) {
        self.png_to = Some(p);
        self.say("Saved");
    }

    pub fn exported_jpeg_to(&mut self, _p: PathBuf) {
        self.say("Saved");
    }

    fn flat(&self) -> Option<Image> {
        self.doc.as_ref().map(crate::doc::compose::flatten)
    }

    /// The bytes for a Save PNG to `path` (or JPEG).
    pub fn file_bytes(&self, png: bool) -> Option<Vec<u8>> {
        let f = self.flat()?;
        Some(if png {
            crate::io::save::png(&f)
        } else {
            crate::io::save::jpeg(&f, 90)
        })
    }

    pub fn picture_action(&mut self, a: PicAction) -> Vec<Effect> {
        self.menu = None;
        let open = self.doc.is_some();
        match a {
            PicAction::New => {
                let (w, h) = self.doc.as_ref().map_or(NEW_SIZE, |d| (d.w, d.h));
                self.size_box = Some(SizeBox {
                    kind: SizeFor::New,
                    w,
                    h,
                    lock: false,
                });
                vec![]
            }
            PicAction::PictureSize if open => {
                let d = self.doc.as_ref().expect("open");
                self.size_box = Some(SizeBox {
                    kind: SizeFor::Picture,
                    w: d.w,
                    h: d.h,
                    lock: true,
                });
                vec![]
            }
            PicAction::Gallery if open => {
                self.finish_pending();
                vec![Effect::ToGallery]
            }
            PicAction::Open => vec![Effect::PickOpen { as_layer: false }],
            PicAction::AddLayer if open => vec![Effect::PickOpen { as_layer: true }],
            PicAction::AddLayer => vec![Effect::PickOpen { as_layer: false }],
            PicAction::PasteNew if open => vec![Effect::Spawn(vec!["--paste".into()])],
            PicAction::PasteNew => vec![Effect::Paste { as_new: true }],
            PicAction::SavePng if open => match self.save_png_target() {
                SaveTarget::To(path) => match self.file_bytes(true) {
                    Some(bytes) => vec![Effect::Write { path, bytes }],
                    None => vec![],
                },
                SaveTarget::Ask { name, folder } => vec![Effect::PickSave {
                    png: true,
                    name,
                    folder,
                }],
            },
            PicAction::ExportJpeg if open => {
                let SaveTarget::Ask { name, folder } = self.save_png_target_asking() else {
                    return vec![];
                };
                vec![Effect::PickSave {
                    png: false,
                    name: name.trim_end_matches(".png").to_string() + ".jpg",
                    folder,
                }]
            }
            PicAction::Undo => {
                self.undo();
                vec![]
            }
            PicAction::Redo => {
                self.redo();
                vec![]
            }
            _ => vec![],
        }
    }

    fn save_png_target_asking(&self) -> SaveTarget {
        let p = self.png_to.clone();
        match (self.save_png_target(), p) {
            (SaveTarget::To(_), Some(p)) => SaveTarget::Ask {
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                folder: p.parent().map(Path::to_path_buf),
            },
            (t, _) => t,
        }
    }

    // ---- Undo ------------------------------------------------------------

    fn record_layers(&mut self, before: (Vec<Layer>, usize, (u32, u32))) {
        self.last_tint = false;
        let Some(doc) = &self.doc else { return };
        self.history.record(Step::Layers {
            before: before.0,
            before_current: before.1,
            after: doc.layers.clone(),
            after_current: doc.current,
            before_size: before.2,
            after_size: (doc.w, doc.h),
        });
        self.changed();
    }

    fn snapshot(&self) -> Option<(Vec<Layer>, usize, (u32, u32))> {
        self.doc
            .as_ref()
            .map(|d| (d.layers.clone(), d.current, (d.w, d.h)))
    }

    fn record_pixels(&mut self, layer: usize, rect: Rect, before: Image) {
        self.last_tint = false;
        let Some(doc) = &self.doc else { return };
        let after = doc.snapshot_rect(layer, rect);
        self.history.record(Step::Pixels {
            layer,
            rect,
            before,
            after,
        });
        self.touched(layer, Some(rect));
    }

    fn finish_pending(&mut self) {
        self.apply_recolour();
        self.stop_typing();
    }

    pub fn undo(&mut self) {
        self.finish_pending();
        self.last_tint = false;
        if let Some(doc) = &mut self.doc
            && self.history.undo(doc)
        {
            self.touched_all();
        }
    }

    pub fn redo(&mut self) {
        self.finish_pending();
        self.last_tint = false;
        if let Some(doc) = &mut self.doc
            && self.history.redo(doc)
        {
            self.touched_all();
        }
    }

    // ---- Selection -----------------------------------------------------

    fn set_selection(&mut self, m: Option<Mask>, add: bool) {
        let Some(doc) = &mut self.doc else { return };
        doc.selection = match (doc.selection.take(), m) {
            (Some(mut old), Some(new)) if add => {
                old.union(&new);
                Some(old)
            }
            (_, m) => m.filter(|m| m.count() > 0),
        };
        self.mask_changed = true;
    }

    /// The current layer flattened onto a picture-sized image, for the wand
    /// to look at.
    fn current_on_picture(&self) -> Option<Image> {
        let doc = self.doc.as_ref()?;
        let l = doc.layers.get(doc.current)?;
        let mut img = Image::new(doc.w, doc.h);
        img.paste(&l.image, l.x, l.y);
        Some(img)
    }

    pub fn wand_at(&mut self, p: (f32, f32), add: bool) {
        let Some(img) = self.current_on_picture() else {
            return;
        };
        if p.0 < 0.0 || p.1 < 0.0 || p.0 >= img.w as f32 || p.1 >= img.h as f32 {
            return;
        }
        let m = wand(&img, p.0 as u32, p.1 as u32, self.wand);
        self.set_selection(Some(m), add);
    }

    fn remove_background(&mut self) {
        let Some(img) = self.current_on_picture() else {
            return;
        };
        let m = remove_background(&img, self.wand);
        if m.count() == 0 {
            self.say("No plain background found");
            return;
        }
        self.set_selection(Some(m), false);
        self.delete_selection();
    }

    pub fn delete_selection(&mut self) {
        self.finish_pending();
        let Some(doc) = &mut self.doc else { return };
        let i = doc.current;
        let Some(sel) = &doc.selection else { return };
        let l = &doc.layers[i];
        let Some(r) = sel.bounds().and_then(|b| {
            b.intersect(Rect {
                x: l.x,
                y: l.y,
                w: l.image.w,
                h: l.image.h,
            })
        }) else {
            return;
        };
        let local = Rect {
            x: r.x - l.x,
            y: r.y - l.y,
            ..r
        };
        let before = doc.snapshot_rect(i, local);
        doc.delete_selection();
        self.record_pixels(i, local, before);
    }

    fn selection_to_layer(&mut self, cut: bool) {
        self.finish_pending();
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let made = if cut {
            doc.cut_to_layer()
        } else {
            doc.copy_to_layer()
        };
        if made.is_some() {
            self.record_layers(before);
            self.touched_all();
        } else {
            self.say("Nothing selected on this layer");
        }
    }

    fn copy(&mut self) -> Vec<Effect> {
        let Some(doc) = &self.doc else { return vec![] };
        let img = match doc.copy_selection() {
            Some(i) => i,
            None => (*doc.layers[doc.current].image).clone(),
        };
        vec![Effect::CopyImage(img)]
    }

    // ---- Tools -------------------------------------------------------------

    /// Choose tool `t` (None: no tool) and show its pill.
    pub fn set_tool(&mut self, t: Option<Tool>) {
        if t != self.tool {
            self.finish_pending();
            self.crop_rect = None;
        }
        self.tool = t;
        self.tool_open = t.is_some();
        self.close_popups();
        self.menu = None;
    }

    /// Close the colour wheel and the font list.
    fn close_popups(&mut self) {
        self.picker = None;
        self.font_search = None;
    }

    fn pic(&self, at: (f32, f32)) -> (f32, f32) {
        self.view.map_or(at, |v| v.to_pic(at))
    }

    /// Restart the recolour preview from its snapshot with the current
    /// settings.
    fn preview_recolour(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        if self.recolouring.is_none() {
            let i = doc.current;
            let l = &doc.layers[i];
            let whole = l.image.bounds();
            let rect = match doc.selection.as_ref().and_then(Mask::bounds) {
                Some(b) => b
                    .intersect(Rect {
                        x: l.x,
                        y: l.y,
                        w: l.image.w,
                        h: l.image.h,
                    })
                    .map(|r| Rect {
                        x: r.x - l.x,
                        y: r.y - l.y,
                        ..r
                    }),
                None => Some(whole),
            };
            let Some(rect) = rect else { return };
            let before = doc.snapshot_rect(i, rect);
            self.recolouring = Some(Recolouring {
                layer: i,
                rect,
                before,
            });
        }
        let Some(rc) = &self.recolouring else { return };
        let l = &mut doc.layers[rc.layer];
        let mut part = rc.before.clone();
        let area = doc
            .selection
            .as_ref()
            .map(|m| (m, l.x + rc.rect.x, l.y + rc.rect.y));
        colour::Recolour::new(self.tint, self.strength, self.hue, self.sat, self.bright)
            .apply(&mut part, area);
        l.pixels().paste(&part, rc.rect.x, rc.rect.y);
        let (layer, rect) = (rc.layer, rc.rect);
        self.touched(layer, Some(rect));
    }

    fn apply_recolour(&mut self) {
        if let Some(rc) = self.recolouring.take() {
            self.record_pixels(rc.layer, rc.rect, rc.before);
            (self.hue, self.sat, self.bright) = (0.0, 0.0, 0.0);
            self.last_tint = true;
        }
    }

    /// A tint is showing or was the last change, so it can be taken off.
    pub fn can_remove_tint(&self) -> bool {
        self.recolouring.is_some() || self.last_tint
    }

    /// Take off the tint being tried, or the one just applied.
    fn remove_tint(&mut self) {
        if let Some(rc) = self.recolouring.take() {
            if let Some(l) = self.doc.as_mut().and_then(|d| d.layers.get_mut(rc.layer)) {
                l.pixels().paste(&rc.before, rc.rect.x, rc.rect.y);
            }
            self.touched(rc.layer, Some(rc.rect));
        } else if self.last_tint {
            self.undo();
        }
        self.last_tint = false;
    }

    pub fn start_text_at(&mut self, p: (f32, f32)) {
        let was_typing = self.typing.is_some();
        self.finish_pending();
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        // Clicking an existing text layer edits it.
        let hit = (0..doc.layers.len()).rev().find(|&i| {
            let l = &doc.layers[i];
            matches!(l.kind, LayerKind::Text(_))
                && l.visible
                && p.0 >= l.x as f32
                && p.1 >= l.y as f32
                && p.0 < (l.x + l.image.w as i32) as f32
                && p.1 < (l.y + l.image.h as i32) as f32
        });
        let (layer, fresh) = match hit {
            Some(i) => {
                doc.current = i;
                if let LayerKind::Text(t) = &doc.layers[i].kind {
                    self.text = TextSpec {
                        text: String::new(),
                        ..t.clone()
                    };
                }
                (i, false)
            }
            // Clicking off the text being written just finishes it.
            None if was_typing => return,
            // New text starts on the picture, never off it.
            None if p.0 < 0.0 || p.1 < 0.0 || p.0 >= doc.w as f32 || p.1 >= doc.h as f32 => {
                return;
            }
            None => {
                let mut l = Layer::raster("Text", Image::new(1, 1));
                l.x = p.0 as i32;
                l.y = p.1 as i32;
                l.kind = LayerKind::Text(TextSpec {
                    text: "Text".into(),
                    ..self.text.clone()
                });
                (doc.add_layer(l), true)
            }
        };
        self.typing = Some(Typing {
            layer,
            before: before.0,
            fresh,
        });
        self.render_text(layer);
    }

    /// The words of the current layer, if it is a text layer.
    pub fn current_text(&self) -> Option<&str> {
        let doc = self.doc.as_ref()?;
        match &doc.layers.get(doc.current)?.kind {
            LayerKind::Text(t) => Some(&t.text),
            _ => None,
        }
    }

    /// Start changing the words of the current text layer.
    fn edit_current_text(&mut self) {
        self.finish_pending();
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &self.doc else { return };
        let i = doc.current;
        let LayerKind::Text(t) = &doc.layers[i].kind else {
            return;
        };
        self.text = TextSpec {
            text: String::new(),
            ..t.clone()
        };
        self.typing = Some(Typing {
            layer: i,
            before: before.0,
            fresh: false,
        });
    }

    fn render_text(&mut self, layer: usize) {
        let Some(doc) = &mut self.doc else { return };
        let Some(l) = doc.layers.get_mut(layer) else {
            return;
        };
        let LayerKind::Text(spec) = &l.kind else {
            return;
        };
        let fonts = self.fonts.get_or_insert_with(Fonts::load);
        l.image = Arc::new(fonts.render(spec));
        self.touched(layer, None);
    }

    fn edit_text(&mut self, f: impl FnOnce(&mut TextSpec, bool)) {
        let Some(t) = &mut self.typing else { return };
        let (layer, fresh) = (t.layer, t.fresh);
        t.fresh = false;
        let Some(doc) = &mut self.doc else { return };
        let Some(l) = doc.layers.get_mut(layer) else {
            return;
        };
        let mut was = None;
        if let LayerKind::Text(spec) = &mut l.kind {
            was = Some((spec.clone(), l.name.clone(), l.image.clone()));
            f(spec, fresh);
            if let Some(first) = spec.text.lines().next() {
                l.name = first.chars().take(24).collect();
            }
        }
        self.render_text(layer);
        // Too big: back to how it was.
        let Some(doc) = &mut self.doc else { return };
        let Some(l) = doc.layers.get_mut(layer) else {
            return;
        };
        if !fits((l.image.w, l.image.h))
            && let Some((spec, name, image)) = was
        {
            l.kind = LayerKind::Text(spec);
            l.name = name;
            l.image = image;
            self.touched(layer, None);
            self.say(TOO_BIG);
        }
    }

    fn stop_typing(&mut self) {
        if let Some(t) = self.typing.take()
            && let Some(doc) = &self.doc
        {
            let before = (t.before, doc.current, (doc.w, doc.h));
            self.record_layers(before);
        }
    }

    /// Change the settings of the text being typed (font, size, style).
    fn restyle_text(&mut self) {
        let spec = self.text.clone();
        self.edit_text(|t, _| {
            t.family = spec.family;
            t.size = spec.size;
            t.colour = spec.colour;
            t.bold = spec.bold;
            t.italic = spec.italic;
        });
    }

    // ---- Transform -------------------------------------------------------

    /// The sizes an edit would make, if it can be told beforehand.
    fn sizes_after(&self, c: Control) -> Vec<(u32, u32)> {
        let Some(doc) = &self.doc else { return vec![] };
        let l = &doc.layers[doc.current];
        let to = (self.size_to.0.max(1), self.size_to.1.max(1));
        match (c, self.whole) {
            (Control::Angle, _) => vec![transform::rotated_size(l.image.w, l.image.h, self.angle)],
            (Control::Resize, false) | (Control::CanvasSize, _) => vec![to],
            (Control::Resize, true) => {
                let (sx, sy) = (to.0 as f32 / doc.w as f32, to.1 as f32 / doc.h as f32);
                let mut v = vec![to];
                v.extend(doc.layers.iter().map(|l| {
                    (
                        (l.image.w as f32 * sx).round() as u32,
                        (l.image.h as f32 * sy).round() as u32,
                    )
                }));
                v
            }
            _ => vec![],
        }
    }

    fn transform(&mut self, c: Control) {
        self.finish_pending();
        if !self.sizes_after(c).into_iter().all(fits) {
            self.say(TOO_BIG);
            return;
        }
        let Some(before) = self.snapshot() else {
            return;
        };
        let whole = self.whole;
        let (angle, size_to) = (self.angle, self.size_to);
        let Some(doc) = &mut self.doc else { return };
        let i = doc.current;
        match (c, whole) {
            (Control::RotateLeft | Control::RotateRight, true) => {
                let deg = if c == Control::RotateRight {
                    90.0
                } else {
                    270.0
                };
                let (w, h) = (doc.w as i32, doc.h as i32);
                for l in &mut doc.layers {
                    let (lw, lh) = (l.image.w as i32, l.image.h as i32);
                    l.image = Arc::new(transform::rotate(&l.image, deg));
                    (l.x, l.y) = if deg == 90.0 {
                        (h - (l.y + lh), l.x)
                    } else {
                        (l.y, w - (l.x + lw))
                    };
                    l.kind = LayerKind::Raster;
                }
                (doc.w, doc.h) = (doc.h, doc.w);
                doc.selection = None;
            }
            (Control::FlipH | Control::FlipV, true) => {
                let (w, h) = (doc.w as i32, doc.h as i32);
                for l in &mut doc.layers {
                    if c == Control::FlipH {
                        transform::flip_h(l.pixels());
                        l.x = w - (l.x + l.image.w as i32);
                    } else {
                        transform::flip_v(l.pixels());
                        l.y = h - (l.y + l.image.h as i32);
                    }
                    l.kind = LayerKind::Raster;
                }
                doc.selection = None;
            }
            (Control::Resize, true) => doc.resize_picture(size_to.0.max(1), size_to.1.max(1)),
            (Control::CanvasSize, _) => {
                doc.canvas_size(size_to.0.max(1), size_to.1.max(1), (0.5, 0.5))
            }
            (Control::RotateLeft, false) => doc.transform_layer(i, |m| transform::rotate(m, 270.0)),
            (Control::RotateRight, false) => doc.transform_layer(i, |m| transform::rotate(m, 90.0)),
            (Control::Angle, _) => {
                doc.transform_layer(i, |m| transform::rotate(m, angle));
                // Turning again shouldn't keep growing clear edges.
                let l = &mut doc.layers[i];
                let (img, dx, dy) = transform::trim(&l.image);
                l.image = Arc::new(img);
                l.x += dx;
                l.y += dy;
            }
            (Control::FlipH, false) => doc.transform_layer(i, |m| {
                let mut m = m.clone();
                transform::flip_h(&mut m);
                m
            }),
            (Control::FlipV, false) => doc.transform_layer(i, |m| {
                let mut m = m.clone();
                transform::flip_v(&mut m);
                m
            }),
            (Control::Resize, false) => doc.transform_layer(i, |m| {
                transform::resize(m, size_to.0.max(1), size_to.1.max(1))
            }),
            (Control::Crop, _) => {
                let Some(r) = self.crop_rect.take() else {
                    self.say("Drag over the picture to choose what to keep");
                    return;
                };
                doc.crop(r);
            }
            _ => return,
        }
        let (w, h) = (doc.w, doc.h);
        self.record_layers(before);
        self.touched_all();
        if whole {
            self.size_to = (w, h);
        }
        self.view = None;
    }

    /// The resize gesture for a press at screen point `at` on an edge or
    /// corner of the current layer.
    fn grab(&self, at: (f32, f32)) -> Option<Gesture> {
        let doc = self.doc.as_ref()?;
        let v = self.view?;
        let l = doc.layers.get(doc.current)?;
        let tol = GRAB / v.zoom;
        let p = v.to_pic(at);
        let (x0, y0) = (l.x as f32, l.y as f32);
        let (x1, y1) = (x0 + l.image.w as f32, y0 + l.image.h as f32);
        if p.0 < x0 - tol || p.0 > x1 + tol || p.1 < y0 - tol || p.1 > y1 + tol {
            return None;
        }
        let side = |v: f32, lo: f32, hi: f32| -> i8 {
            let (dl, dh) = ((v - lo).abs(), (v - hi).abs());
            if dl <= tol && dl <= dh {
                -1
            } else if dh <= tol {
                1
            } else {
                0
            }
        };
        let handle = (side(p.0, x0, x1), side(p.1, y0, y1));
        if handle == (0, 0) {
            return None;
        }
        let start = [x0, y0, x1 - x0, y1 - y0];
        Some(Gesture::Resize {
            layer: l.id,
            handle,
            start,
            rect: start,
        })
    }

    /// A press with the Select tool at screen point `at` (picture point
    /// `p`): grab the current layer's edge to resize it; else a click off
    /// the selection lets it go; else the layer there is chosen and moved
    /// (a double click on text edits it).
    fn select_press(&mut self, at: (f32, f32), p: (f32, f32)) -> Vec<Effect> {
        self.finish_pending();
        let double = self.last_press.is_some_and(|(t, q)| {
            t.elapsed() < Duration::from_millis(400)
                && (q.0 - at.0).abs() + (q.1 - at.1).abs() < 8.0
        });
        self.last_press = Some((Instant::now(), at));
        // A double click on text edits it, even near its edge.
        if double
            && let Some(i) = self.layer_at(p)
            && let Some(doc) = &mut self.doc
            && matches!(doc.layers[i].kind, LayerKind::Text(_))
        {
            doc.current = i;
            self.set_tool(Some(Tool::Text));
            self.edit_current_text();
            return vec![];
        }
        if let Some(g) = self.grab(at) {
            self.gesture = g;
            return vec![];
        }
        let Some(doc) = &self.doc else { return vec![] };
        if let Some(sel) = &doc.selection {
            let (x, y) = (p.0.floor() as i32, p.1.floor() as i32);
            let on = x >= 0
                && y >= 0
                && (x as u32) < doc.w
                && (y as u32) < doc.h
                && sel.get(x as u32, y as u32) > 0;
            if !on {
                self.set_selection(None, false);
                return vec![];
            }
        }
        let Some(i) = self.layer_at(p) else {
            self.gesture = Gesture::Pan { last: at };
            return vec![];
        };
        let Some(doc) = &mut self.doc else {
            return vec![];
        };
        doc.current = i;
        let l = &doc.layers[i];
        self.gesture = Gesture::MoveLayer {
            from: p,
            start: (l.x, l.y),
            layer: l.id,
            before: doc.layers.clone(),
        };
        self.reset_size_to();
        vec![]
    }

    /// The layer at picture point `p`: the topmost shown one with paint
    /// there, else the current one if `p` is inside it.
    fn layer_at(&self, p: (f32, f32)) -> Option<usize> {
        let doc = self.doc.as_ref()?;
        let (x, y) = (p.0.floor() as i32, p.1.floor() as i32);
        let inside = |l: &Layer| {
            x >= l.x && y >= l.y && x < l.x + l.image.w as i32 && y < l.y + l.image.h as i32
        };
        (0..doc.layers.len())
            .rev()
            .find(|&i| {
                let l = &doc.layers[i];
                l.visible && inside(l) && l.image.get((x - l.x) as u32, (y - l.y) as u32)[3] > 0
            })
            .or_else(|| inside(&doc.layers[doc.current]).then_some(doc.current))
    }

    /// Give layer `id` the place and size `r` (x, y, w, h). A text layer
    /// dragged by a corner keeps its words: its letters grow instead.
    fn resize_layer_to(&mut self, id: u64, handle: (i8, i8), r: [f32; 4]) {
        let (w, h) = (r[2] as u32, r[3] as u32);
        if !fits((w, h)) {
            self.say(TOO_BIG);
            return;
        }
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let Some(i) = doc.layers.iter().position(|l| l.id == id) else {
            return;
        };
        let l = &mut doc.layers[i];
        let k = w as f32 / l.image.w.max(1) as f32;
        (l.x, l.y) = (r[0].round() as i32, r[1].round() as i32);
        let corner = handle.0 != 0 && handle.1 != 0;
        if let (LayerKind::Text(spec), true) = (&mut l.kind, corner) {
            spec.size = (spec.size * k).clamp(4.0, 800.0);
            self.render_text(i);
        } else {
            l.image = Arc::new(transform::resize(&l.image, w, h));
            l.kind = LayerKind::Raster;
        }
        self.record_layers(before);
        self.touched_all();
        self.reset_size_to();
    }

    /// The layer being resized and where it would be now (x, y, w, h).
    pub fn stretched(&self) -> Option<(u64, [f32; 4])> {
        match &self.gesture {
            Gesture::Resize { layer, rect, .. } => Some((*layer, *rect)),
            _ => None,
        }
    }

    /// The current layer's edges to show as a dotted line (x, y, w, h).
    pub fn layer_outline(&self) -> Option<[f32; 4]> {
        let shows = match self.tool {
            Some(Tool::Select) => true,
            Some(Tool::Transform) => !self.whole,
            _ => false,
        };
        if !shows {
            return None;
        }
        if let Some((_, r)) = self.stretched() {
            return Some(r);
        }
        let doc = self.doc.as_ref()?;
        let l = doc.layers.get(doc.current)?;
        Some([l.x as f32, l.y as f32, l.image.w as f32, l.image.h as f32])
    }

    // ---- Colour wheel and fonts -------------------------------------------

    /// Set colour `which` from the wheel centred at `c`, pressed at `at`.
    fn pick_wheel(&mut self, which: ColourFor, c: (f32, f32), at: (f32, f32)) {
        let (h, s) = wheel_at(((at.0 - c.0) / WHEEL_R, (at.1 - c.1) / WHEEL_R));
        // From black, a hue would stay black: go to full brightness.
        if self.hsv[2] < 0.1 {
            self.hsv[2] = 1.0;
        }
        (self.hsv[0], self.hsv[1]) = (h, s);
        self.set_colour(which, hsv_to_rgb(self.hsv));
    }

    /// Set colour `which`'s brightness from the strip at `x0`, `w` wide.
    fn pick_shade(&mut self, which: ColourFor, x0: f32, w: f32, at: (f32, f32)) {
        self.hsv[2] = ((at.0 - x0) / w.max(1.0)).clamp(0.0, 1.0);
        self.set_colour(which, hsv_to_rgb(self.hsv));
    }

    /// The wheel follows a colour set some other way.
    fn sync_wheel(&mut self) {
        if let Some(w) = self.picker {
            self.hsv = rgb_to_hsv(self.colour_of(w));
        }
    }

    fn load_families(&mut self) {
        if self.families.is_empty() {
            let f = self.fonts.get_or_insert_with(Fonts::load);
            self.families = f.families();
        }
    }

    /// The fonts the search matches (indices into the families).
    pub fn font_matches(&self) -> Vec<usize> {
        let q = self
            .font_search
            .as_ref()
            .map(|f| f.query.to_lowercase())
            .unwrap_or_default();
        self.families
            .iter()
            .enumerate()
            .filter(|(_, f)| f.to_lowercase().contains(q.trim()))
            .map(|(i, _)| i)
            .collect()
    }

    fn toggle_fonts(&mut self) {
        if self.font_search.take().is_some() {
            return;
        }
        self.picker = None;
        self.load_families();
        let at = self
            .families
            .iter()
            .position(|f| f == &self.text.family)
            .unwrap_or(0);
        self.font_search = Some(FontSearch {
            query: String::new(),
            first: at.saturating_sub(FONT_ROWS / 2),
        });
    }

    fn pick_font(&mut self, i: usize) {
        if let Some(f) = self.families.get(i) {
            self.text.family = f.clone();
            self.font_search = None;
            self.after_setting(Control::Font);
        }
    }

    fn scroll_fonts(&mut self, d: i64) {
        let n = self.font_matches().len();
        if let Some(fs) = &mut self.font_search {
            let last = n.saturating_sub(FONT_ROWS) as i64;
            fs.first = (fs.first as i64 + d).clamp(0, last) as usize;
        }
    }

    // ---- Settings in pills --------------------------------------------

    /// What a number control currently says.
    pub fn number(&self, c: Control) -> Option<f32> {
        Some(match c {
            Control::WandTolerance => self.wand.tolerance as f32,
            Control::Size => self.paint_opts().size,
            Control::Hardness => self.paint_opts().hardness * 100.0,
            Control::Opacity => self.paint_opts().opacity * 100.0,
            Control::Strength => self.strength * 100.0,
            Control::Hue => self.hue,
            Control::Saturation => self.sat * 100.0,
            Control::Brightness => self.bright * 100.0,
            Control::TextSize => self.text.size,
            Control::Angle => self.angle,
            Control::Width => self.size_to.0 as f32,
            Control::Height => self.size_to.1 as f32,
            Control::LayerX | Control::LayerY => {
                let d = self.doc.as_ref()?;
                let l = d.layers.get(d.current)?;
                (if c == Control::LayerX { l.x } else { l.y }) as f32
            }
            Control::DialogWidth => self.size_box?.w as f32,
            Control::DialogHeight => self.size_box?.h as f32,
            _ => return None,
        })
    }

    fn paint_opts(&self) -> &BrushOpts {
        if self.tool == Some(Tool::Eraser) {
            &self.eraser
        } else {
            &self.brush
        }
    }

    fn paint_opts_mut(&mut self) -> &mut BrushOpts {
        if self.tool == Some(Tool::Eraser) {
            &mut self.eraser
        } else {
            &mut self.brush
        }
    }

    /// Nudge a number control by `steps` (scroll notches or drag).
    pub fn nudge(&mut self, c: Control, steps: f32) {
        let clamp = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi);
        match c {
            Control::WandTolerance => {
                self.wand.tolerance = clamp(self.wand.tolerance as f32 + steps, 0.0, 100.0) as u8
            }
            Control::Size => {
                let o = self.paint_opts_mut();
                o.size = clamp(o.size + steps, 1.0, 500.0);
            }
            Control::Hardness => {
                let o = self.paint_opts_mut();
                o.hardness = clamp(o.hardness + steps / 100.0, 0.0, 1.0);
            }
            Control::Opacity => {
                let o = self.paint_opts_mut();
                o.opacity = clamp(o.opacity + steps / 100.0, 0.01, 1.0);
            }
            Control::Strength => self.strength = clamp(self.strength + steps / 100.0, 0.0, 1.0),
            Control::Hue => self.hue = clamp(self.hue + steps, -180.0, 180.0),
            Control::Saturation => self.sat = clamp(self.sat + steps / 100.0, -1.0, 1.0),
            Control::Brightness => self.bright = clamp(self.bright + steps / 100.0, -1.0, 1.0),
            Control::TextSize => self.text.size = clamp(self.text.size + steps, 4.0, 800.0),
            Control::Angle => self.angle = clamp(self.angle + steps, -180.0, 180.0),
            Control::Width | Control::Height => {
                let Some(doc) = &self.doc else { return };
                let (lw, lh) = if self.whole {
                    (doc.w, doc.h)
                } else {
                    let l = &doc.layers[doc.current];
                    (l.image.w, l.image.h)
                };
                let (mut w, mut h) = self.size_to;
                if c == Control::Width {
                    w = clamp(w as f32 + steps, 1.0, 16384.0) as u32;
                    if self.lock {
                        h = ((w as f32 * lh as f32 / lw.max(1) as f32).round() as u32).max(1);
                    }
                } else {
                    h = clamp(h as f32 + steps, 1.0, 16384.0) as u32;
                    if self.lock {
                        w = ((h as f32 * lw as f32 / lh.max(1) as f32).round() as u32).max(1);
                    }
                }
                self.size_to = (w, h);
            }
            Control::LayerX | Control::LayerY => {
                let Some(before) = self.snapshot() else {
                    return;
                };
                let Some(doc) = &mut self.doc else { return };
                let l = &mut doc.layers[doc.current];
                let v = if c == Control::LayerX {
                    &mut l.x
                } else {
                    &mut l.y
                };
                *v = (*v as f32 + steps).round().clamp(-100_000.0, 100_000.0) as i32;
                self.record_layers(before);
            }
            Control::DialogWidth | Control::DialogHeight => {
                let ratio = self.doc.as_ref().map(|d| d.w as f32 / d.h.max(1) as f32);
                let Some(b) = &mut self.size_box else { return };
                let lock = b.lock && b.kind == SizeFor::Picture;
                if c == Control::DialogWidth {
                    b.w = clamp(b.w as f32 + steps, 1.0, 16384.0) as u32;
                    if let (true, Some(r)) = (lock, ratio) {
                        b.h = ((b.w as f32 / r).round() as u32).clamp(1, 16384);
                    }
                } else {
                    b.h = clamp(b.h as f32 + steps, 1.0, 16384.0) as u32;
                    if let (true, Some(r)) = (lock, ratio) {
                        b.w = ((b.h as f32 * r).round() as u32).clamp(1, 16384);
                    }
                }
            }
            Control::Font => {
                self.load_families();
                if self.families.is_empty() {
                    return;
                }
                let at = self
                    .families
                    .iter()
                    .position(|f| f == &self.text.family)
                    .unwrap_or(0) as i64;
                let n = self.families.len() as i64;
                let to = (at + steps.signum() as i64).rem_euclid(n);
                self.text.family = self.families[to as usize].clone();
            }
            Control::Colour(which) => {
                // Scrolling a colour chip turns its hue.
                let c = self.colour_of(which);
                let mut lch = colour::to_oklch([c[0], c[1], c[2], 255]);
                lch[2] += steps.to_radians() * 6.0;
                let out = colour::from_oklch(lch, 255);
                self.set_colour(which, [out[0], out[1], out[2]]);
                self.sync_wheel();
            }
            _ => return,
        }
        self.after_setting(c);
    }

    pub fn colour_of(&self, which: ColourFor) -> [u8; 3] {
        let c = match which {
            ColourFor::Brush => self.brush.colour,
            ColourFor::Text => self.text.colour,
            ColourFor::Tint => return self.tint,
        };
        [c[0], c[1], c[2]]
    }

    fn set_colour(&mut self, which: ColourFor, c: [u8; 3]) {
        match which {
            ColourFor::Brush => self.brush.colour = [c[0], c[1], c[2], 255],
            ColourFor::Text => self.text.colour = [c[0], c[1], c[2], 255],
            ColourFor::Tint => self.tint = c,
        }
        self.after_setting(Control::Colour(which));
    }

    /// Settings that show at once on the picture.
    fn after_setting(&mut self, c: Control) {
        match c {
            Control::Strength
            | Control::Hue
            | Control::Saturation
            | Control::Brightness
            | Control::Colour(ColourFor::Tint) => self.preview_recolour(),
            Control::Font
            | Control::TextSize
            | Control::Bold
            | Control::Italic
            | Control::Colour(ColourFor::Text) => self.restyle_text(),
            _ => {}
        }
    }

    fn click_control(&mut self, c: Control) -> Vec<Effect> {
        match c {
            Control::WandSmooth => self.wand.smooth = !self.wand.smooth,
            Control::RemoveBackground => self.remove_background(),
            Control::DeleteSelection => self.delete_selection(),
            Control::CutToLayer => self.selection_to_layer(true),
            Control::CopySelection => return self.copy(),
            Control::SelectNone => self.set_selection(None, false),
            Control::Colour(w) => {
                if self.picker == Some(w) {
                    self.picker = None;
                } else {
                    self.font_search = None;
                    self.picker = Some(w);
                    self.sync_wheel();
                }
            }
            Control::Apply => self.apply_recolour(),
            Control::RemoveTint => self.remove_tint(),
            Control::DialogLock => {
                if let Some(b) = &mut self.size_box {
                    b.lock = !b.lock;
                }
            }
            Control::DialogCancel => self.size_box = None,
            Control::DialogCreate => return self.create_from_box(),
            Control::DialogScale | Control::DialogCanvas => self.size_picture(c),
            Control::EditText => self.edit_current_text(),
            Control::Bold => {
                self.text.bold = !self.text.bold;
                self.after_setting(c);
            }
            Control::Italic => {
                self.text.italic = !self.text.italic;
                self.after_setting(c);
            }
            Control::Font => self.toggle_fonts(),
            Control::WholePicture => {
                self.whole = !self.whole;
                self.reset_size_to();
            }
            Control::LockAspect => self.lock = !self.lock,
            Control::RotateLeft
            | Control::RotateRight
            | Control::FlipH
            | Control::FlipV
            | Control::Angle
            | Control::Resize
            | Control::Crop
            | Control::CanvasSize => self.transform(c),
            _ => {}
        }
        vec![]
    }

    /// Set a number control to exactly `v` (in the units it shows).
    pub fn set_number(&mut self, c: Control, v: f32) {
        if let Some(now) = self.number(c) {
            self.nudge(c, v - now);
        }
    }

    /// Finish typing a number in: the value is used if it reads as one.
    fn finish_entering(&mut self) {
        if let Some((c, text)) = self.entering.take()
            && let Ok(v) = text.trim().parse::<f32>()
            && v.is_finite()
        {
            self.set_number(c, v);
        }
    }

    /// The size box's Create: a new picture of that size (in a new drop
    /// when one is open here).
    fn create_from_box(&mut self) -> Vec<Effect> {
        let Some(b) = self.size_box.take() else {
            return vec![];
        };
        if !fits((b.w, b.h)) {
            self.say(TOO_BIG);
            return vec![];
        }
        if self.doc.is_some() {
            return vec![Effect::Spawn(vec![
                "--new".into(),
                format!("{}x{}", b.w, b.h),
            ])];
        }
        self.new_picture_sized((b.w, b.h));
        vec![]
    }

    /// The size box's Scale picture or Change canvas.
    fn size_picture(&mut self, c: Control) {
        let Some(b) = self.size_box else { return };
        let (was_whole, was_to) = (self.whole, self.size_to);
        (self.whole, self.size_to) = (true, (b.w, b.h));
        let act = if c == Control::DialogScale {
            Control::Resize
        } else {
            Control::CanvasSize
        };
        self.transform(act);
        self.whole = was_whole;
        if self.doc.as_ref().is_some_and(|d| (d.w, d.h) == (b.w, b.h)) {
            self.size_box = None;
        }
        self.size_to = was_to;
        self.reset_size_to();
    }

    fn reset_size_to(&mut self) {
        if let Some(doc) = &self.doc {
            self.size_to = if self.whole {
                (doc.w, doc.h)
            } else {
                let l = &doc.layers[doc.current];
                (l.image.w, l.image.h)
            };
        }
    }

    // ---- Layers ------------------------------------------------------------

    fn layer_action(&mut self, i: usize, a: LayerAction) -> Vec<Effect> {
        self.menu = None;
        self.finish_pending();
        let Some(before) = self.snapshot() else {
            return vec![];
        };
        let Some(doc) = &mut self.doc else {
            return vec![];
        };
        if i >= doc.layers.len() {
            return vec![];
        }
        match a {
            LayerAction::Copy => return vec![Effect::CopyImage((*doc.layers[i].image).clone())],
            LayerAction::Paste => {
                doc.current = i;
                return vec![Effect::Paste { as_new: false }];
            }
            LayerAction::Duplicate => {
                doc.duplicate(i);
            }
            LayerAction::MergeDown => {
                if doc.merged_size(i).is_some_and(|s| !fits(s)) {
                    self.say(TOO_BIG);
                    return vec![];
                }
                if !doc.merge_down(i) {
                    self.say("Nothing below to merge into");
                    return vec![];
                }
            }
            LayerAction::Hide => doc.layers[i].visible = !doc.layers[i].visible,
            LayerAction::Rename => {
                self.renaming = Some((i, doc.layers[i].name.clone()));
                return vec![];
            }
            LayerAction::EditText => {
                doc.current = i;
                self.set_tool(Some(Tool::Text));
                self.edit_current_text();
                return vec![];
            }
            LayerAction::Delete => doc.remove_layer(i),
        }
        self.record_layers(before);
        self.touched_all();
        vec![]
    }

    fn add_layer(&mut self) {
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let name = doc.next_name();
        let i = doc.add_layer(Layer::raster(&name, Image::new(doc.w, doc.h)));
        self.record_layers(before);
        self.touched(i, None);
    }

    fn finish_rename(&mut self) {
        let Some((i, name)) = self.renaming.take() else {
            return;
        };
        let Some(before) = self.snapshot() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let name = name.trim();
        if let Some(l) = doc.layers.get_mut(i)
            && !name.is_empty()
            && l.name != name
        {
            l.name = name.to_string();
            self.record_layers(before);
        }
    }

    // ---- Input -------------------------------------------------------------

    /// Handle `input`; `on` is the bead, pill or menu item under the
    /// pointer (None: the picture or empty space).
    pub fn on(&mut self, input: Input, on: Option<Target>) -> Vec<Effect> {
        match input {
            Input::Resize(w) => {
                if self.win != w {
                    self.win = w;
                    self.view = None;
                }
                vec![]
            }
            Input::Move { at } => {
                self.pointer = at;
                self.hover = on;
                self.drag(at);
                vec![]
            }
            Input::Down { at, button, mods } => self.press(at, button, mods, on),
            Input::Up { at, .. } => {
                self.release(at);
                vec![]
            }
            Input::Scroll {
                at,
                delta,
                pixels,
                mods,
            } => {
                self.scroll(at, delta, pixels, mods, on);
                vec![]
            }
            Input::Key { key, mods, down } => self.key(key, mods, down),
            Input::Text(s) => {
                self.typed(&s);
                vec![]
            }
        }
    }

    fn typed(&mut self, s: &str) {
        if let Some((_, text)) = &mut self.entering {
            text.extend(
                s.chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-'),
            );
            return;
        }
        if let Some(fs) = &mut self.font_search {
            fs.query.extend(s.chars().filter(|c| !c.is_control()));
            fs.first = 0;
            return;
        }
        if let Some((_, name)) = &mut self.renaming {
            name.extend(s.chars().filter(|c| !c.is_control()));
            return;
        }
        if self.typing.is_some() {
            let s: String = s.chars().filter(|c| !c.is_control()).collect();
            if s.is_empty() {
                return;
            }
            self.edit_text(|t, fresh| {
                if fresh {
                    t.text.clear();
                }
                t.text.push_str(&s);
            });
        }
    }

    fn key(&mut self, key: Key, mods: Mods, down: bool) -> Vec<Effect> {
        if key == Key::Space && !mods.ctrl {
            self.space = down;
            if self.typing.is_none()
                && self.renaming.is_none()
                && self.font_search.is_none()
                && self.entering.is_none()
            {
                return vec![];
            }
        }
        if !down {
            return vec![];
        }
        // Writing takes the keys first.
        if let Some((_, text)) = &mut self.entering {
            match key {
                Key::Enter => self.finish_entering(),
                Key::Escape => self.entering = None,
                Key::Backspace | Key::Delete => {
                    text.pop();
                }
                _ => {}
            }
            return vec![];
        }
        if let Some((_, name)) = &mut self.renaming {
            match key {
                Key::Enter => self.finish_rename(),
                Key::Escape => self.renaming = None,
                Key::Backspace => {
                    name.pop();
                }
                _ => {}
            }
            return vec![];
        }
        if self.font_search.is_some() && !mods.ctrl {
            match key {
                Key::Escape => self.font_search = None,
                Key::Enter => {
                    if let Some(&i) = self.font_matches().first() {
                        self.pick_font(i);
                    }
                }
                Key::Backspace => {
                    if let Some(fs) = &mut self.font_search {
                        fs.query.pop();
                        fs.first = 0;
                    }
                }
                _ => {}
            }
            return vec![];
        }
        if self.typing.is_some() && !mods.ctrl {
            match key {
                Key::Escape => self.stop_typing(),
                Key::Enter => self.edit_text(|t, fresh| {
                    if fresh {
                        t.text.clear();
                    }
                    t.text.push('\n');
                }),
                Key::Backspace | Key::Delete => self.edit_text(|t, fresh| {
                    if fresh {
                        t.text.clear();
                    } else {
                        t.text.pop();
                    }
                }),
                // Letters and spaces arrive as Text.
                _ => {}
            }
            return vec![];
        }
        if key == Key::Escape {
            // First closes what's open; then lets go of the tool.
            if self.menu.is_some() || self.picker.is_some() || self.size_box.is_some() {
                self.menu = None;
                self.picker = None;
                self.size_box = None;
                return vec![];
            }
            if !self.busy() {
                self.crop_rect = None;
                self.set_selection(None, false);
                self.set_tool(None);
            }
            return vec![];
        }
        let Some(cmd) = shortcut(&key, mods) else {
            return vec![];
        };
        // Mid-drag, only the view may change: the drag holds on to its layer.
        if self.busy()
            && !matches!(
                cmd,
                Command::ZoomIn | Command::ZoomOut | Command::Fit | Command::Actual
            )
        {
            return vec![];
        }
        self.command(cmd)
    }

    fn command(&mut self, cmd: Command) -> Vec<Effect> {
        match cmd {
            Command::Tool(t) => self.set_tool(Some(t)),
            Command::Copy => return self.copy(),
            Command::Cut => {
                let fx = self.copy();
                self.delete_selection();
                return fx;
            }
            Command::Paste => return vec![Effect::Paste { as_new: false }],
            Command::DeleteSelection => {
                // Nothing selected: the key takes the whole layer.
                if let Some(doc) = &self.doc
                    && doc.selection.is_none()
                {
                    let i = doc.current;
                    return self.layer_action(i, LayerAction::Delete);
                }
                self.delete_selection();
            }
            Command::CutToLayer => self.selection_to_layer(true),
            Command::MergeDown => {
                if let Some(i) = self.doc.as_ref().map(|d| d.current) {
                    return self.layer_action(i, LayerAction::MergeDown);
                }
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::SavePng => return self.picture_action(PicAction::SavePng),
            Command::Picture(a) => return self.picture_action(a),
            Command::ZoomIn => self.zoom(1.25, None),
            Command::ZoomOut => self.zoom(0.8, None),
            Command::Fit => self.view = None,
            Command::Actual => {
                let c = (self.win.0 / 2.0, self.win.1 / 2.0);
                if let Some(v) = &mut self.view {
                    v.zoom_at(1.0 / v.zoom, c);
                }
            }
            Command::SelectNone => self.set_selection(None, false),
        }
        vec![]
    }

    fn zoom(&mut self, k: f32, at: Option<(f32, f32)>) {
        let at = at.unwrap_or((self.win.0 / 2.0, self.win.1 / 2.0));
        if let Some(v) = &mut self.view {
            v.zoom_at(k, at);
        }
    }

    fn scroll(
        &mut self,
        at: (f32, f32),
        delta: (f32, f32),
        pixels: bool,
        mods: Mods,
        on: Option<Target>,
    ) {
        if let Some(Target::Control(c)) = on {
            let notch = if pixels { delta.1 / 20.0 } else { delta.1 };
            let step = if mods.shift { 10.0 } else { 1.0 };
            self.nudge(c, notch.signum() * step);
            return;
        }
        if matches!(on, Some(Target::FontPick(_) | Target::FontSearch)) {
            let notch = if pixels { delta.1 / 20.0 } else { delta.1 };
            self.scroll_fonts(if notch > 0.0 { -1 } else { 1 });
            return;
        }
        if matches!(
            on,
            Some(Target::Layer(_) | Target::LayerUp | Target::LayerDown)
        ) {
            let n = self.doc.as_ref().map_or(0, |d| d.layers.len());
            let d = if delta.1 > 0.0 { -1 } else { 1 };
            self.layer_first = (self.layer_first as i64 + d).clamp(0, n as i64) as usize;
            return;
        }
        if mods.ctrl {
            let k = if pixels {
                (delta.1 / 200.0).exp()
            } else {
                1.15f32.powf(delta.1)
            };
            self.zoom(k, Some(at));
        } else if let (Some(v), Some(doc)) = (&mut self.view, &self.doc) {
            let d = if pixels {
                delta
            } else {
                (delta.0 * 40.0, delta.1 * 40.0)
            };
            v.pan_by(d, (doc.w, doc.h), self.win);
        }
    }

    fn press(
        &mut self,
        at: (f32, f32),
        button: Button,
        mods: Mods,
        on: Option<Target>,
    ) -> Vec<Effect> {
        self.pointer = at;
        if self.renaming.is_some() && !matches!(on, Some(Target::Backing)) {
            self.finish_rename();
        }
        if let Some((c, _)) = &self.entering
            && on != Some(Target::Control(*c))
        {
            self.finish_entering();
        }
        if button == Button::Middle || (button == Button::Primary && self.space) {
            self.gesture = Gesture::Pan { last: at };
            return vec![];
        }
        if let Some(t) = on {
            return self.press_target(t, at, button);
        }
        let popup = self.picker.is_some() || self.font_search.is_some();
        if self.menu.take().is_some() || self.size_box.take().is_some() || popup {
            self.close_popups();
            return vec![];
        }
        if button != Button::Primary || self.doc.is_none() {
            return vec![];
        }
        let p = self.pic(at);
        if mods.alt
            && matches!(self.tool, Some(Tool::Brush | Tool::Text | Tool::Recolour))
            && let Some(c) = self.colour_at(p)
        {
            let which = match self.tool {
                Some(Tool::Brush) => ColourFor::Brush,
                Some(Tool::Text) => ColourFor::Text,
                _ => ColourFor::Tint,
            };
            self.set_colour(which, c);
            self.sync_wheel();
            return vec![];
        }
        let Some(tool) = self.tool else {
            // No tool: the picture only pans.
            self.gesture = Gesture::Pan { last: at };
            return vec![];
        };
        match tool {
            Tool::Wand => {
                self.finish_pending();
                self.wand_at(p, mods.shift);
            }
            Tool::Lasso => {
                self.finish_pending();
                self.gesture = Gesture::Lasso {
                    points: vec![p],
                    add: mods.shift,
                };
            }
            Tool::Brush | Tool::Eraser => {
                self.finish_pending();
                let mode = if tool == Tool::Brush {
                    PaintMode::Brush
                } else {
                    PaintMode::Eraser
                };
                let o = *self.paint_opts();
                let Some(doc) = &mut self.doc else {
                    return vec![];
                };
                let i = doc.current;
                let before = doc.layers[i].image.clone();
                let sel = doc.selection.clone();
                let stroke = Stroke::begin(&mut doc.layers[i], p, &o, mode, sel.as_ref());
                let (lx, ly) = (doc.layers[i].x, doc.layers[i].y);
                let layer = doc.layers[i].id;
                if let Some(r) = stroke.touched() {
                    self.touched(
                        i,
                        Some(Rect {
                            x: r.x - lx,
                            y: r.y - ly,
                            ..r
                        }),
                    );
                }
                self.gesture = Gesture::Stroke {
                    stroke,
                    mode,
                    layer,
                    before,
                };
            }
            Tool::Select => return self.select_press(at, p),
            Tool::Text => self.start_text_at(p),
            Tool::Recolour => self.preview_recolour(),
            Tool::Transform => {
                self.gesture = if self.whole {
                    Gesture::Crop { from: p, to: p }
                } else if let Some(g) = self.grab(at) {
                    g
                } else {
                    Gesture::Pan { last: at }
                };
            }
        }
        vec![]
    }

    fn press_target(&mut self, t: Target, at: (f32, f32), button: Button) -> Vec<Effect> {
        match t {
            Target::Tool(tool) => {
                // The chosen tool's bead again: its pill closes (or reopens).
                if self.tool == Some(tool) && self.menu.is_none() {
                    self.tool_open = !self.tool_open;
                    self.close_popups();
                } else {
                    self.set_tool(Some(tool));
                }
            }
            Target::PictureBead => {
                self.menu = if self.menu == Some(t) { None } else { Some(t) };
            }
            Target::Picture(a) | Target::Start(a) => return self.picture_action(a),
            Target::Layer(i) => {
                if button == Button::Secondary {
                    self.menu = if self.menu == Some(t) { None } else { Some(t) };
                } else {
                    self.finish_pending();
                    if let Some(doc) = &mut self.doc {
                        doc.current = i.min(doc.layers.len() - 1);
                    }
                    self.reset_size_to();
                    self.gesture = Gesture::LayerDrag { from: i, y: at.1 };
                }
            }
            Target::LayerPlus => self.add_layer(),
            Target::LayerUp => self.layer_first = self.layer_first.saturating_sub(1),
            Target::LayerDown => self.layer_first += 1,
            Target::LayerMenu(i, a) => return self.layer_action(i, a),
            Target::Control(c) => {
                if self.number(c).is_some() {
                    self.gesture = Gesture::Number {
                        control: c,
                        last_x: at.0,
                        moved: false,
                    };
                    if c == Control::Font {
                        return self.click_control(c);
                    }
                } else {
                    return self.click_control(c);
                }
            }
            Target::Wheel(which, x, y) => {
                let centre = (x as f32, y as f32);
                self.pick_wheel(which, centre, at);
                self.gesture = Gesture::Wheel { which, centre };
            }
            Target::Shade(which, x0, w) => {
                let (x0, w) = (x0 as f32, w as f32);
                self.pick_shade(which, x0, w, at);
                self.gesture = Gesture::Shade { which, x0, w };
            }
            Target::FontPick(i) => self.pick_font(i),
            Target::FontSearch => {}
            Target::Recent(n) => {
                if let Some(r) = self.recent.get(n).cloned()
                    && let Err(e) = self.open_kept(r.id)
                {
                    self.say(format!("That picture couldn't be opened: {e}"));
                }
            }
            Target::Forget(n) => {
                if let Some(r) = self.recent.get(n).cloned() {
                    self.store.forget(&r.id);
                    self.recent = self.store.recent();
                }
            }
            Target::Backing => {}
        }
        vec![]
    }

    fn drag(&mut self, at: (f32, f32)) {
        let p = self.pic(at);
        let o = *self.paint_opts();
        match &mut self.gesture {
            Gesture::None => {}
            Gesture::Pan { last } => {
                let d = (at.0 - last.0, at.1 - last.1);
                *last = at;
                if let (Some(v), Some(doc)) = (&mut self.view, &self.doc) {
                    v.pan_by(d, (doc.w, doc.h), self.win);
                }
            }
            Gesture::Stroke {
                stroke,
                mode,
                layer,
                ..
            } => {
                let (mode, id) = (*mode, *layer);
                let Some(doc) = &mut self.doc else { return };
                let Some(layer) = doc.layers.iter().position(|l| l.id == id) else {
                    self.gesture = Gesture::None;
                    return;
                };
                let sel = doc.selection.clone();
                let before = stroke.touched();
                stroke.to(&mut doc.layers[layer], p, &o, mode, sel.as_ref());
                if let Some(r) = stroke.touched()
                    && Some(r) != before
                {
                    let l = &doc.layers[layer];
                    let local = Rect {
                        x: r.x - l.x,
                        y: r.y - l.y,
                        ..r
                    };
                    self.touched(layer, Some(local));
                }
            }
            Gesture::Lasso { points, .. } => points.push(p),
            Gesture::MoveLayer {
                from, start, layer, ..
            } => {
                let (dx, dy) = ((p.0 - from.0).round() as i32, (p.1 - from.1).round() as i32);
                let (id, start) = (*layer, *start);
                if let Some(l) = self
                    .doc
                    .as_mut()
                    .and_then(|d| d.layers.iter_mut().find(|l| l.id == id))
                {
                    l.x = start.0 + dx;
                    l.y = start.1 + dy;
                }
                self.changed();
            }
            Gesture::Crop { to, .. } => *to = p,
            Gesture::Wheel { which, centre } => {
                let (which, centre) = (*which, *centre);
                self.pick_wheel(which, centre, at);
            }
            Gesture::Shade { which, x0, w } => {
                let (which, x0, w) = (*which, *x0, *w);
                self.pick_shade(which, x0, w, at);
            }
            Gesture::Resize {
                handle,
                start,
                rect,
                ..
            } => *rect = resized(*start, *handle, p),
            Gesture::LayerDrag { y, .. } => *y = at.1,
            Gesture::Number {
                control,
                last_x,
                moved,
            } => {
                let d = at.0 - *last_x;
                if d.abs() >= 4.0 {
                    let c = *control;
                    *last_x = at.0;
                    *moved = true;
                    let steps = (d / 4.0).round();
                    self.nudge(c, steps);
                }
            }
        }
    }

    fn release(&mut self, at: (f32, f32)) {
        match std::mem::replace(&mut self.gesture, Gesture::None) {
            Gesture::Stroke {
                stroke,
                layer,
                before,
                ..
            } => {
                let Some(doc) = &self.doc else { return };
                let Some(layer) = doc.layers.iter().position(|l| l.id == layer) else {
                    return;
                };
                if let Some(r) = stroke.touched() {
                    let l = &doc.layers[layer];
                    let local = Rect {
                        x: r.x - l.x,
                        y: r.y - l.y,
                        ..r
                    };
                    if let Some(local) = local.intersect(l.image.bounds()) {
                        self.record_pixels(layer, local, before.crop(local));
                    }
                }
            }
            Gesture::Lasso { points, add } => {
                if let Some(doc) = &self.doc {
                    let m = lasso(&points, doc.w, doc.h);
                    self.set_selection(Some(m), add);
                }
            }
            Gesture::MoveLayer { before, .. } => {
                if let Some(doc) = &self.doc {
                    let b = (before, doc.current, (doc.w, doc.h));
                    if b.0 != doc.layers {
                        self.record_layers(b);
                    }
                }
            }
            Gesture::Crop { from, to } => {
                let (x0, y0) = (
                    from.0.min(to.0).round() as i32,
                    from.1.min(to.1).round() as i32,
                );
                let (x1, y1) = (
                    from.0.max(to.0).round() as i32,
                    from.1.max(to.1).round() as i32,
                );
                self.crop_rect = (x1 - x0 >= 2 && y1 - y0 >= 2).then(|| Rect {
                    x: x0,
                    y: y0,
                    w: (x1 - x0) as u32,
                    h: (y1 - y0) as u32,
                });
            }
            Gesture::Resize {
                layer,
                handle,
                start,
                rect,
            } => {
                if rect != start {
                    self.resize_layer_to(layer, handle, rect);
                }
            }
            // "Turn by" turns when clicked, not dragged.
            Gesture::Number {
                control: Control::Angle,
                moved: false,
                ..
            } => self.transform(Control::Angle),
            // Other numbers, clicked: type an exact value in.
            Gesture::Number {
                control,
                moved: false,
                ..
            } => self.entering = Some((control, String::new())),
            Gesture::LayerDrag { from, y } => {
                // Dropped on another layer's bead: take its place.
                let Some(to) = self.layer_drop_target(y) else {
                    return;
                };
                if to != from {
                    let Some(before) = self.snapshot() else {
                        return;
                    };
                    if let Some(doc) = &mut self.doc {
                        doc.move_layer(from, to);
                    }
                    self.record_layers(before);
                    self.touched_all();
                }
            }
            _ => {}
        }
        let _ = at;
    }

    /// Which layer's bead is nearest height `y`.
    fn layer_drop_target(&self, y: f32) -> Option<usize> {
        let n = self.doc.as_ref()?.layers.len();
        let slots = crate::ui::layout::layer_beads(self.win, n, self.layer_first);
        slots
            .beads
            .iter()
            .min_by(|a, b| (a.1.1 - y).abs().total_cmp(&(b.1.1 - y).abs()))
            .map(|(i, _)| *i)
    }

    /// The picture's colour at picture pixel `p` (all visible layers).
    fn colour_at(&self, p: (f32, f32)) -> Option<[u8; 3]> {
        let doc = self.doc.as_ref()?;
        let (x, y) = (p.0.floor() as i32, p.1.floor() as i32);
        if x < 0 || y < 0 || x >= doc.w as i32 || y >= doc.h as i32 {
            return None;
        }
        let mut c = [0u8; 4];
        for l in doc.layers.iter().filter(|l| l.visible) {
            let (lx, ly) = (x - l.x, y - l.y);
            if lx >= 0 && ly >= 0 && (lx as u32) < l.image.w && (ly as u32) < l.image.h {
                c = crate::doc::compose::over(c, l.image.get(lx as u32, ly as u32));
            }
        }
        Some([c[0], c[1], c[2]])
    }

    pub fn busy(&self) -> bool {
        !matches!(self.gesture, Gesture::None)
    }

    /// A drag on the picture is under way (pills step aside).
    pub fn hides_pills(&self) -> bool {
        !matches!(
            self.gesture,
            Gesture::None | Gesture::Number { .. } | Gesture::Wheel { .. } | Gesture::Shade { .. }
        )
    }

    pub fn lasso_points(&self) -> Option<&[(f32, f32)]> {
        match &self.gesture {
            Gesture::Lasso { points, .. } => Some(points),
            _ => None,
        }
    }

    pub fn crop_drag(&self) -> Option<((f32, f32), (f32, f32))> {
        match &self.gesture {
            Gesture::Crop { from, to } => Some((*from, *to)),
            _ => None,
        }
    }

    pub fn typing_layer(&self) -> Option<usize> {
        self.typing.as_ref().map(|t| t.layer)
    }

    pub fn recolouring(&self) -> bool {
        self.recolouring.is_some()
    }

    /// Run a test script (debug builds): `wand:x,y`, `delete`,
    /// `tint:rrggbb,strength`, `cut`, `tool:name`, `wheel` (brush colour
    /// wheel open), `fonts` (font list open), `size` (picture size box), separated by `;`.
    pub fn run_demo(&mut self, script: &str) -> Result<(), String> {
        for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (name, arg) = step.split_once(':').unwrap_or((step, ""));
            let nums = || -> Vec<f32> {
                arg.split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect()
            };
            match name {
                "wand" => {
                    let n = nums();
                    let (x, y) = (*n.first().ok_or("wand:x,y")?, *n.get(1).ok_or("wand:x,y")?);
                    self.wand_at((x, y), false);
                }
                "delete" => self.delete_selection(),
                "cut" => self.selection_to_layer(true),
                "removebg" => self.remove_background(),
                "tint" => {
                    let (hex, s) = arg.split_once(',').ok_or("tint:rrggbb,strength")?;
                    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16)
                        .map_err(|e| e.to_string())?;
                    self.tint = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
                    self.strength = s.trim().parse().map_err(|_| "strength")?;
                    self.preview_recolour();
                    self.apply_recolour();
                }
                "tool" => {
                    let t = crate::ui::layout::TOOLS
                        .into_iter()
                        .find(|t| t.name().to_lowercase().starts_with(arg))
                        .ok_or("tool:name")?;
                    self.set_tool(Some(t));
                }
                "wheel" => {
                    self.set_tool(Some(Tool::Brush));
                    self.click_control(Control::Colour(ColourFor::Brush));
                }
                "size" => {
                    self.picture_action(PicAction::PictureSize);
                }
                "fonts" => {
                    self.set_tool(Some(Tool::Text));
                    self.toggle_fonts();
                }
                other => return Err(format!("unknown demo step {other}")),
            }
        }
        Ok(())
    }
}

/// Layer place `s` (x, y, w, h) with `handle` dragged to picture point
/// `p`: the opposite side stays put; a corner keeps the shape.
pub fn resized(s: [f32; 4], handle: (i8, i8), p: (f32, f32)) -> [f32; 4] {
    let [x, y, w, h] = s;
    let ax = if handle.0 < 0 { x + w } else { x };
    let ay = if handle.1 < 0 { y + h } else { y };
    let rw = ((p.0 - ax) * handle.0 as f32).max(1.0);
    let rh = ((p.1 - ay) * handle.1 as f32).max(1.0);
    let (nw, nh) = match handle {
        (0, _) => (w, rh),
        (_, 0) => (rw, h),
        _ => {
            let k = (rw / w).max(rh / h);
            (w * k, h * k)
        }
    };
    let (nw, nh) = (nw.round().max(1.0), nh.round().max(1.0));
    let nx = if handle.0 < 0 { ax - nw } else { x };
    let ny = if handle.1 < 0 { ay - nh } else { y };
    [nx, ny, nw, nh]
}

#[cfg(test)]
#[path = "editor_tests.rs"]
mod tests;
