use super::*;
use crate::{doc::image::Image, io::store::Store, ui::layout::Tool};

fn ed() -> (Editor, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (Editor::new(Store::new(dir.path().to_path_buf())), dir)
}

fn picture(w: u32, h: u32) -> Image {
    let mut i = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            i.set(x, y, [255, 255, 255, 255]);
        }
    }
    i
}

fn key(c: char, ctrl: bool, shift: bool) -> Input {
    Input::Key {
        key: Key::Char(c),
        mods: Mods {
            ctrl,
            shift,
            alt: false,
        },
        down: true,
    }
}

#[test]
fn shortcut_table() {
    let m = |ctrl, shift| Mods {
        ctrl,
        shift,
        alt: false,
    };
    let k = Key::Char;
    let cases = [
        (k('v'), m(false, false), Command::Tool(Tool::Move)),
        (k('w'), m(false, false), Command::Tool(Tool::Wand)),
        (k('l'), m(false, false), Command::Tool(Tool::Lasso)),
        (k('b'), m(false, false), Command::Tool(Tool::Brush)),
        (k('e'), m(false, false), Command::Tool(Tool::Eraser)),
        (k('t'), m(false, false), Command::Tool(Tool::Text)),
        (k('r'), m(false, false), Command::Tool(Tool::Recolour)),
        (k('c'), m(true, false), Command::Copy),
        (k('x'), m(true, false), Command::Cut),
        (k('v'), m(true, false), Command::Paste),
        (Key::Delete, m(false, false), Command::DeleteSelection),
        (k('j'), m(true, false), Command::CutToLayer),
        (k('e'), m(true, false), Command::MergeDown),
        (k('z'), m(true, false), Command::Undo),
        (k('z'), m(true, true), Command::Redo),
        (k('s'), m(true, true), Command::SavePng),
        (k('o'), m(true, false), Command::Picture(PicAction::Open)),
        (k('n'), m(true, false), Command::Picture(PicAction::New)),
        (k('+'), m(false, false), Command::ZoomIn),
        (k('='), m(false, false), Command::ZoomIn),
        (k('-'), m(false, false), Command::ZoomOut),
        (k('0'), m(false, false), Command::Fit),
        (k('1'), m(false, false), Command::Actual),
    ];
    for (key, mods, want) in cases {
        assert_eq!(shortcut(&key, mods), Some(want), "{key:?} {mods:?}");
    }
    assert_eq!(shortcut(&k('q'), m(false, false)), None);
}

#[test]
fn save_png_never_overwrites_origin_without_asking() {
    let (mut e, _d) = ed();
    e.open_image(
        picture(4, 4),
        Some(PathBuf::from("/home/u/Pictures/cat.png")),
    );
    match e.save_png_target() {
        SaveTarget::Ask { name, folder } => {
            assert_eq!(name, "cat.png");
            assert_eq!(
                folder.as_deref(),
                Some(std::path::Path::new("/home/u/Pictures"))
            );
        }
        t => panic!("{t:?}"),
    }
    e.saved_png_to(PathBuf::from("/home/u/Pictures/cat-edit.png"));
    assert_eq!(
        e.save_png_target(),
        SaveTarget::To(PathBuf::from("/home/u/Pictures/cat-edit.png"))
    );
    // A pasted picture has no origin: a name is still suggested.
    let (mut p, _d2) = ed();
    p.open_image(picture(2, 2), None);
    assert!(
        matches!(p.save_png_target(), SaveTarget::Ask { ref name, folder: None } if name == "Untitled.png")
    );
}

#[test]
fn start_screen_lists_recent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    for _ in 0..2 {
        let id = store.create(None);
        store.save(&id, &crate::doc::Doc::new(3, 3), None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let e = Editor::new(Store::new(dir.path().to_path_buf()));
    assert!(e.doc.is_none());
    assert_eq!(e.recent.len(), 2);
    let scene = crate::ui::build::build(&e, (900.0, 650.0));
    let targets: Vec<_> = scene.targets.iter().map(|(_, t)| *t).collect();
    assert!(targets.contains(&Target::Recent(0)) && targets.contains(&Target::Recent(1)));
    assert!(targets.contains(&Target::Start(PicAction::New)));
    assert!(targets.contains(&Target::Start(PicAction::Open)));
    assert!(targets.contains(&Target::Start(PicAction::PasteNew)));
}

#[test]
fn second_picture_spawns_process() {
    let (mut e, _d) = ed();
    // With nothing open, New makes the picture right here.
    let fx = e.picture_action(PicAction::New);
    assert!(fx.is_empty(), "{fx:?}");
    assert!(e.doc.is_some());
    for (a, arg) in [(PicAction::New, "--new"), (PicAction::PasteNew, "--paste")] {
        let fx = e.picture_action(a);
        assert_eq!(fx, vec![Effect::Spawn(vec![arg.to_string()])], "{a:?}");
    }
    // Open asks for files; what comes back opens in new drops.
    assert_eq!(
        e.picture_action(PicAction::Open),
        vec![Effect::PickOpen { as_layer: false }]
    );
    let fx = e.opened(vec![PathBuf::from("/a/b.png")], false);
    assert_eq!(fx, vec![Effect::Spawn(vec!["/a/b.png".to_string()])]);
    // Add as layer stays in this picture.
    assert_eq!(
        e.picture_action(PicAction::AddLayer),
        vec![Effect::PickOpen { as_layer: true }]
    );
}

#[test]
fn wand_click_then_delete_clears_background() {
    let (mut e, _d) = ed();
    let mut img = picture(40, 40);
    for y in 15..25 {
        for x in 15..25 {
            img.set(x, y, [200, 0, 0, 255]);
        }
    }
    e.open_image(img, None);
    e.run_demo("wand:1,1;delete").unwrap();
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert_eq!(l.image.get(1, 1)[3], 0);
    assert_eq!(l.image.get(20, 20), [200, 0, 0, 255]);
    // And it can be undone.
    e.on(key('z', true, false), None);
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image.get(1, 1)[3], 255);
}

#[test]
fn demo_tint_recolours_selection() {
    let (mut e, _d) = ed();
    let mut img = picture(20, 20);
    for y in 5..10 {
        for x in 5..10 {
            img.set(x, y, [40, 160, 150, 255]);
        }
    }
    e.open_image(img, None);
    e.run_demo("wand:6,6;tint:8a2be2,1.0").unwrap();
    let l = &e.doc.as_ref().unwrap().layers[0];
    let c = l.image.get(7, 7);
    assert!(c[2] > c[1], "{c:?} not violet-ish");
    assert_eq!(l.image.get(0, 0), [255, 255, 255, 255]);
}

#[test]
fn bad_demo_is_an_error() {
    let (mut e, _d) = ed();
    e.open_image(picture(2, 2), None);
    assert!(e.run_demo("explode:1").is_err());
}

#[test]
fn typing_shortcut_letters_while_writing_text_types() {
    let (mut e, _d) = ed();
    e.open_image(picture(50, 50), None);
    e.set_tool(Tool::Text);
    e.start_text_at((10.0, 10.0));
    e.on(Input::Text("bw".into()), None);
    assert_eq!(e.tool, Tool::Text);
    match &e.doc.as_ref().unwrap().layers[e.doc.as_ref().unwrap().current].kind {
        crate::doc::LayerKind::Text(t) => assert_eq!(t.text, "bw"),
        k => panic!("{k:?}"),
    }
}

fn down(at: (f32, f32)) -> Input {
    Input::Down {
        at,
        button: Button::Primary,
        mods: Mods::default(),
    }
}

#[test]
fn undo_mid_stroke_does_not_panic() {
    let (mut e, _d) = ed();
    e.open_image(picture(40, 40), None);
    e.on(down((0.0, 0.0)), Some(Target::LayerPlus));
    e.set_tool(Tool::Brush);
    e.on(down((10.0, 10.0)), None);
    e.on(key('z', true, false), None);
    e.on(key('z', true, false), None);
    e.on(Input::Move { at: (20.0, 20.0) }, None);
    e.on(
        Input::Up {
            at: (20.0, 20.0),
            button: Button::Primary,
        },
        None,
    );
}

#[test]
fn merge_mid_move_does_not_panic() {
    let (mut e, _d) = ed();
    e.open_image(picture(40, 40), None);
    e.on(down((0.0, 0.0)), Some(Target::LayerPlus));
    e.set_tool(Tool::Move);
    e.on(down((10.0, 10.0)), None);
    e.on(key('e', true, false), None);
    e.on(Input::Move { at: (20.0, 20.0) }, None);
    e.on(
        Input::Up {
            at: (20.0, 20.0),
            button: Button::Primary,
        },
        None,
    );
}

#[test]
fn paste_as_new_with_picture_open_opens_a_new_drop() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    let fx = e.pasted(Ok(picture(2, 2)), true);
    assert_eq!(fx, vec![Effect::Spawn(vec!["--paste".into()])]);
    assert_eq!(e.doc.as_ref().unwrap().w, 4, "the open picture stays");
}

#[test]
fn new_picture_mid_stroke_ends_the_stroke() {
    let (mut e, _d) = ed();
    e.open_image(picture(40, 40), None);
    e.set_tool(Tool::Brush);
    e.on(down((10.0, 10.0)), None);
    e.open_image(picture(5, 5), None);
    e.on(Input::Move { at: (30.0, 30.0) }, None);
    e.on(
        Input::Up {
            at: (30.0, 30.0),
            button: Button::Primary,
        },
        None,
    );
    assert!(!e.busy());
}

fn press(e: &mut Editor, c: Control) {
    e.on(down((0.0, 0.0)), Some(Target::Control(c)));
    e.on(
        Input::Up {
            at: (0.0, 0.0),
            button: Button::Primary,
        },
        None,
    );
}

fn note(e: &Editor) -> String {
    e.note.as_ref().map(|(t, _)| t.clone()).unwrap_or_default()
}

#[test]
fn free_turn_refused_when_too_big() {
    let (mut e, _d) = ed();
    e.open_image(picture(16000, 10), None);
    e.set_tool(Tool::Transform);
    e.angle = 45.0;
    press(&mut e, Control::Angle);
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert_eq!((l.image.w, l.image.h), (16000, 10), "turned anyway");
    assert!(note(&e).contains("too big"), "{}", note(&e));
}

#[test]
fn free_turn_trims_clear_edges() {
    let (mut e, _d) = ed();
    let mut img = Image::new(100, 100);
    for y in 45..55 {
        for x in 45..55 {
            img.set(x, y, [9, 9, 9, 255]);
        }
    }
    e.open_image(img, None);
    e.set_tool(Tool::Transform);
    e.angle = 15.0;
    for _ in 0..6 {
        press(&mut e, Control::Angle);
    }
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert!(
        l.image.w <= 20 && l.image.h <= 20,
        "grew to {}x{}",
        l.image.w,
        l.image.h
    );
}

#[test]
fn canvas_size_refused_when_too_big() {
    let (mut e, _d) = ed();
    e.open_image(picture(10, 10), None);
    e.set_tool(Tool::Transform);
    e.whole = true;
    e.size_to = (16384, 16384);
    press(&mut e, Control::CanvasSize);
    assert_eq!(e.doc.as_ref().unwrap().w, 10);
    assert!(note(&e).contains("too big"));
}

#[test]
fn merge_of_far_apart_layers_refused() {
    let (mut e, _d) = ed();
    e.open_image(picture(2, 2), None);
    let doc = e.doc.as_mut().unwrap();
    let mut far = crate::doc::Layer::raster("far", picture(1, 1));
    far.x = 20_000;
    doc.add_layer(far);
    let fx = e.on(key('e', true, false), None);
    assert!(fx.is_empty());
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 2);
    assert!(note(&e).contains("too big"));
}

#[test]
fn text_too_tall_is_refused() {
    let (mut e, _d) = ed();
    e.open_image(picture(50, 50), None);
    e.set_tool(Tool::Text);
    e.text.size = 800.0;
    e.start_text_at((1.0, 1.0));
    // Ink on every line (blank lines have no ink to measure).
    for _ in 0..30 {
        e.on(Input::Text("x".into()), None);
        e.on(
            Input::Key {
                key: Key::Enter,
                mods: Mods::default(),
                down: true,
            },
            None,
        );
    }
    e.on(Input::Text("x".into()), None);
    let d = e.doc.as_ref().unwrap();
    assert!(d.layers[d.current].image.h <= 16384);
    assert!(note(&e).contains("too big"));
}

#[test]
fn a_kept_picture_opens_in_one_drop_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let id = store.create(None);
    store.save(&id, &crate::doc::Doc::new(3, 3), None).unwrap();
    let mut a = Editor::new(Store::new(dir.path().to_path_buf()));
    let mut b = Editor::new(Store::new(dir.path().to_path_buf()));
    assert!(a.open_kept(id.clone()).is_ok());
    let err = b.open_kept(id.clone()).unwrap_err();
    assert!(err.to_string().contains("another drop"), "{err}");
    assert!(b.doc.is_none());
    drop(a);
    assert!(b.open_kept(id).is_ok());
}

#[test]
fn due_save_carries_layer_versions() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    let job = e.due_save(true).unwrap();
    let id0 = job.doc.layers[0].id;
    assert!(job.versions.contains_key(&id0));
}

#[test]
#[ignore]
fn recolour_preview_fast_on_big_layer() {
    let (mut e, _d) = ed();
    let mut img = Image::new(4000, 4000);
    for (i, p) in img.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *p = [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8, 255];
    }
    e.open_image(img, None);
    let t = std::time::Instant::now();
    e.run_demo("tint:8a2be2,0.7").unwrap();
    assert!(t.elapsed().as_secs_f32() < 1.0, "took {:?}", t.elapsed());
}
