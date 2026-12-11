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
        (k('v'), m(false, false), Command::Tool(Tool::Select)),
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
    // With nothing open, New makes the picture right here (after its size).
    let fx = e.picture_action(PicAction::New);
    assert!(fx.is_empty(), "{fx:?}");
    press(&mut e, Control::DialogCreate);
    assert!(e.doc.is_some());
    let fx = e.picture_action(PicAction::PasteNew);
    assert_eq!(fx, vec![Effect::Spawn(vec!["--paste".to_string()])]);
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
    e.set_tool(Some(Tool::Text));
    e.start_text_at((10.0, 10.0));
    e.on(Input::Text("bw".into()), None);
    assert_eq!(e.tool, Some(Tool::Text));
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
    e.set_tool(Some(Tool::Brush));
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
    e.set_tool(Some(Tool::Select));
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
    e.set_tool(Some(Tool::Brush));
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
    e.set_tool(Some(Tool::Transform));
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
    e.set_tool(Some(Tool::Transform));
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
    e.set_tool(Some(Tool::Transform));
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
    e.set_tool(Some(Tool::Text));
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

fn up(e: &mut Editor, at: (f32, f32)) {
    e.on(
        Input::Up {
            at,
            button: Button::Primary,
        },
        None,
    );
}

fn esc() -> Input {
    Input::Key {
        key: Key::Escape,
        mods: Mods::default(),
        down: true,
    }
}

fn plain(k: Key) -> Input {
    Input::Key {
        key: k,
        mods: Mods::default(),
        down: true,
    }
}

#[test]
fn clicking_the_chosen_tool_again_closes_its_pill() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    e.set_tool(Some(Tool::Brush));
    assert!(e.tool_open);
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Brush)));
    assert!(!e.tool_open, "second click closes");
    assert_eq!(e.tool, Some(Tool::Brush), "the tool stays chosen");
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Brush)));
    assert!(e.tool_open, "third click opens again");
    e.on(down((0.0, 0.0)), Some(Target::Tool(Tool::Wand)));
    assert!(e.tool_open && e.tool == Some(Tool::Wand));
}

#[test]
fn clicking_a_layer_again_closes_its_menu() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    let right = Input::Down {
        at: (0.0, 0.0),
        button: Button::Secondary,
        mods: Mods::default(),
    };
    e.on(right.clone(), Some(Target::Layer(0)));
    assert_eq!(e.menu, Some(Target::Layer(0)));
    e.on(right, Some(Target::Layer(0)));
    assert_eq!(e.menu, None);
}

#[test]
fn escape_puts_the_tool_down() {
    let (mut e, _d) = ed();
    e.open_image(picture(20, 20), None);
    e.set_tool(Some(Tool::Brush));
    press(&mut e, Control::Colour(ColourFor::Brush));
    assert!(e.picker.is_some());
    e.on(esc(), None);
    assert!(e.picker.is_none(), "first closes the wheel");
    assert_eq!(e.tool, Some(Tool::Brush));
    e.on(esc(), None);
    assert_eq!(e.tool, None, "then the tool goes");
    // With no tool, pressing the picture paints nothing.
    let before = e.doc.as_ref().unwrap().layers[0].image.clone();
    e.on(down((10.0, 10.0)), None);
    e.on(Input::Move { at: (12.0, 12.0) }, None);
    up(&mut e, (12.0, 12.0));
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image, before);
}

#[test]
fn backspace_with_nothing_selected_deletes_the_layer() {
    let (mut e, _d) = ed();
    e.open_image(picture(20, 20), None);
    e.on(down((0.0, 0.0)), Some(Target::LayerPlus));
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 2);
    e.on(plain(Key::Backspace), None);
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 1);
    // With a selection it only clears the selection's pixels.
    e.set_tool(Some(Tool::Wand));
    e.wand_at((5.0, 5.0), false);
    e.on(plain(Key::Backspace), None);
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 1);
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image.get(5, 5)[3], 0);
    e.undo();
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image.get(5, 5)[3], 255);
}

#[test]
fn colour_wheel_sets_hue_saturation_and_brightness() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    e.set_tool(Some(Tool::Brush));
    press(&mut e, Control::Colour(ColourFor::Brush));
    assert_eq!(e.picker, Some(ColourFor::Brush));
    // Right edge of the wheel: pure red, even from the black brush.
    let c = (200, 200);
    e.on(
        down((200.0 + WHEEL_R, 200.0)),
        Some(Target::Wheel(ColourFor::Brush, c.0, c.1)),
    );
    up(&mut e, (0.0, 0.0));
    assert_eq!(e.colour_of(ColourFor::Brush), [255, 0, 0]);
    // Halfway along the strip: half as bright.
    e.on(
        down((150.0, 300.0)),
        Some(Target::Shade(ColourFor::Brush, 100, 100)),
    );
    up(&mut e, (0.0, 0.0));
    let r = e.colour_of(ColourFor::Brush);
    assert!(
        (r[0] as i32 - 128).abs() <= 1 && r[1] == 0 && r[2] == 0,
        "{r:?}"
    );
    // The tint colour too.
    e.set_tool(Some(Tool::Recolour));
    press(&mut e, Control::Colour(ColourFor::Tint));
    e.on(
        down((200.0, 200.0 - WHEEL_R)),
        Some(Target::Wheel(ColourFor::Tint, c.0, c.1)),
    );
    let t = e.colour_of(ColourFor::Tint);
    assert!(
        t[1] > 200 && t[0] < 140 && t[2] < 140,
        "a quarter turn is green: {t:?}"
    );
}

#[test]
fn a_tint_can_be_removed() {
    let (mut e, _d) = ed();
    e.open_image(picture(10, 10), None);
    let white = e.doc.as_ref().unwrap().layers[0].image.clone();
    e.set_tool(Some(Tool::Recolour));
    e.strength = 1.0;
    e.tint = [220, 38, 38];
    e.bright = -0.3;
    // Trying it, then taking it off.
    e.on(down((5.0, 5.0)), None);
    assert!(e.can_remove_tint());
    assert_ne!(e.doc.as_ref().unwrap().layers[0].image, white);
    press(&mut e, Control::RemoveTint);
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image, white);
    assert!(!e.can_remove_tint());
    // Applying it, then taking it off.
    e.bright = -0.3;
    e.on(down((5.0, 5.0)), None);
    press(&mut e, Control::Apply);
    assert!(e.can_remove_tint());
    press(&mut e, Control::RemoveTint);
    assert_eq!(e.doc.as_ref().unwrap().layers[0].image, white);
}

#[test]
fn font_list_searches() {
    let (mut e, _d) = ed();
    e.open_image(picture(4, 4), None);
    e.set_tool(Some(Tool::Text));
    e.families = vec![
        "Inter".into(),
        "Noto Sans".into(),
        "Noto Serif".into(),
        "Mono".into(),
    ];
    press(&mut e, Control::Font);
    assert!(e.font_search.is_some());
    assert_eq!(e.font_matches().len(), 4);
    e.on(Input::Text("serif".into()), None);
    assert_eq!(e.font_matches(), vec![2]);
    // Letters go to the search, not to tool shortcuts.
    e.on(key('b', false, false), None);
    assert_eq!(e.tool, Some(Tool::Text));
    e.on(plain(Key::Backspace), None);
    assert_eq!(e.font_search.as_ref().unwrap().query, "seri");
    e.on(plain(Key::Enter), None);
    assert_eq!(e.text.family, "Noto Serif");
    assert!(e.font_search.is_none());
    // Click the font row again: the list closes.
    press(&mut e, Control::Font);
    press(&mut e, Control::Font);
    assert!(e.font_search.is_none());
    press(&mut e, Control::Font);
    e.on(down((0.0, 0.0)), Some(Target::FontPick(3)));
    assert_eq!(e.text.family, "Mono");
}

#[test]
fn change_text_rewrites_a_text_layer() {
    let (mut e, _d) = ed();
    e.open_image(picture(50, 50), None);
    e.set_tool(Some(Tool::Text));
    e.start_text_at((5.0, 5.0));
    e.on(Input::Text("Hi".into()), None);
    e.on(esc(), None);
    assert_eq!(e.current_text(), Some("Hi"));
    assert_eq!(e.typing_layer(), None);
    press(&mut e, Control::EditText);
    assert!(e.typing_layer().is_some());
    e.on(plain(Key::Backspace), None);
    e.on(plain(Key::Backspace), None);
    e.on(Input::Text("Bye".into()), None);
    e.on(esc(), None);
    assert_eq!(e.current_text(), Some("Bye"));
    e.undo();
    assert_eq!(e.current_text(), Some("Hi"));
}

#[test]
fn resized_corner_keeps_shape_edge_stretches() {
    let s = [10.0, 20.0, 100.0, 50.0];
    // Bottom-right corner pulled out to double width.
    assert_eq!(
        resized(s, (1, 1), (210.0, 30.0)),
        [10.0, 20.0, 200.0, 100.0]
    );
    // Top-left corner pulled in: the bottom-right corner stays.
    assert_eq!(resized(s, (-1, -1), (60.0, 0.0)), [-30.0, 0.0, 140.0, 70.0]);
    // Right edge: only wider.
    assert_eq!(
        resized(s, (1, 0), (160.0, 999.0)),
        [10.0, 20.0, 150.0, 50.0]
    );
    // Top edge: only taller, upward.
    assert_eq!(resized(s, (0, -1), (999.0, 0.0)), [10.0, 0.0, 100.0, 70.0]);
    // Past the other side: one pixel, never flipped.
    assert_eq!(resized(s, (1, 0), (-50.0, 0.0))[2], 1.0);
}

#[test]
fn dragging_a_layer_corner_resizes_it() {
    let (mut e, _d) = ed();
    e.open_image(picture(100, 50), None);
    e.set_tool(Some(Tool::Transform));
    e.view = Some(crate::view::View {
        zoom: 1.0,
        pan: (0.0, 0.0),
    });
    assert_eq!(e.layer_outline(), Some([0.0, 0.0, 100.0, 50.0]));
    e.on(down((99.0, 49.0)), None);
    e.on(Input::Move { at: (200.0, 60.0) }, None);
    assert_eq!(e.stretched().map(|s| s.1), Some([0.0, 0.0, 200.0, 100.0]));
    up(&mut e, (200.0, 60.0));
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert_eq!((l.image.w, l.image.h, l.x, l.y), (200, 100, 0, 0));
    // Left edge: narrower from the left, same height.
    e.on(down((1.0, 50.0)), None);
    e.on(Input::Move { at: (50.0, 70.0) }, None);
    up(&mut e, (50.0, 70.0));
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert_eq!((l.image.w, l.image.h, l.x, l.y), (150, 100, 50, 0));
    e.undo();
    let l = &e.doc.as_ref().unwrap().layers[0];
    assert_eq!((l.image.w, l.x), (200, 0));
    // The middle of the layer is not a grip.
    e.on(down((100.0, 50.0)), None);
    assert!(e.stretched().is_none());
}

fn layer(e: &Editor) -> &crate::doc::Layer {
    let d = e.doc.as_ref().unwrap();
    &d.layers[d.current]
}

fn type_in(e: &mut Editor, c: Control, text: &str) {
    press(e, c);
    assert_eq!(
        e.entering.as_ref().map(|x| x.0),
        Some(c),
        "click starts typing"
    );
    e.on(Input::Text(text.into()), None);
    e.on(plain(Key::Enter), None);
}

#[test]
fn back_to_gallery_keeps_the_picture_and_shows_it() {
    let (mut e, _d) = ed();
    e.open_image(picture(8, 8), None);
    assert_eq!(
        e.picture_action(PicAction::Gallery),
        vec![Effect::ToGallery]
    );
    // What the app does: keep it, then close.
    let job = e.due_save(true).unwrap();
    e.store
        .save_with(&job.id, &job.doc, None, &job.versions)
        .unwrap();
    e.close_picture();
    assert!(e.doc.is_none());
    assert_eq!(e.recent.len(), 1);
    // Its claim was let go: it opens again here.
    let id = e.recent[0].id.clone();
    e.open_kept(id).unwrap();
    assert_eq!(e.doc.as_ref().unwrap().w, 8);
}

#[test]
fn text_is_placed_only_on_the_picture() {
    let (mut e, _d) = ed();
    e.open_image(picture(300, 200), None);
    e.set_tool(Some(Tool::Text));
    e.start_text_at((380.0, 10.0));
    e.start_text_at((-3.0, 10.0));
    assert_eq!(
        e.doc.as_ref().unwrap().layers.len(),
        1,
        "nothing off the picture"
    );
    e.start_text_at((10.0, 10.0));
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 2);
    // Clicking away from the text being written only finishes it.
    e.start_text_at((280.0, 190.0));
    assert_eq!(e.doc.as_ref().unwrap().layers.len(), 2);
    assert_eq!(e.typing_layer(), None);
}

#[test]
fn select_tool_picks_moves_and_lets_go_of_selections() {
    let (mut e, _d) = ed();
    e.open_image(picture(100, 100), None);
    e.view = Some(crate::view::View {
        zoom: 1.0,
        pan: (0.0, 0.0),
    });
    // A small red layer at (40, 40).
    let doc = e.doc.as_mut().unwrap();
    let mut red = crate::doc::Layer::raster("red", picture(10, 10));
    (red.x, red.y) = (40, 40);
    doc.add_layer(red);
    doc.current = 0;
    e.set_tool(Some(Tool::Select));
    assert!(e.tool_open);
    // Click on it: chosen; drag: moved.
    e.on(down((45.0, 45.0)), None);
    assert_eq!(e.doc.as_ref().unwrap().current, 1);
    e.on(Input::Move { at: (55.0, 50.0) }, None);
    up(&mut e, (55.0, 50.0));
    assert_eq!((layer(&e).x, layer(&e).y), (50, 45));
    // Click off it (well inside the background): the background is chosen.
    e.on(down((20.0, 80.0)), None);
    up(&mut e, (20.0, 80.0));
    assert_eq!(e.doc.as_ref().unwrap().current, 0);
    // With a selection, a click outside it lets it go and nothing else.
    e.set_tool(Some(Tool::Lasso));
    e.on(down((10.0, 10.0)), None);
    for p in [(30.0, 10.0), (30.0, 30.0), (10.0, 30.0)] {
        e.on(Input::Move { at: p }, None);
    }
    up(&mut e, (10.0, 30.0));
    assert!(e.doc.as_ref().unwrap().selection.is_some());
    e.set_tool(Some(Tool::Select));
    e.on(down((60.0, 60.0)), None);
    up(&mut e, (60.0, 60.0));
    assert!(e.doc.as_ref().unwrap().selection.is_none());
    assert_eq!(e.doc.as_ref().unwrap().current, 0);
    // The chosen layer's edges show and can be dragged.
    assert!(e.layer_outline().is_some());
}

#[test]
fn select_tool_double_click_edits_text() {
    let (mut e, _d) = ed();
    e.open_image(picture(200, 100), None);
    e.view = Some(crate::view::View {
        zoom: 1.0,
        pan: (0.0, 0.0),
    });
    e.set_tool(Some(Tool::Text));
    e.start_text_at((20.0, 20.0));
    e.on(Input::Text("Hello".into()), None);
    e.on(esc(), None);
    e.set_tool(Some(Tool::Select));
    e.doc.as_mut().unwrap().current = 0;
    // Find a painted pixel of the text to click on.
    let l = &e.doc.as_ref().unwrap().layers[1];
    let (px, py) = (0..l.image.h)
        .flat_map(|y| (0..l.image.w).map(move |x| (x, y)))
        .find(|&(x, y)| l.image.get(x, y)[3] > 200)
        .unwrap();
    let at = (
        (l.x + px as i32) as f32 + 0.5,
        (l.y + py as i32) as f32 + 0.5,
    );
    e.on(down(at), None);
    up(&mut e, at);
    assert_eq!(e.doc.as_ref().unwrap().current, 1);
    e.on(down(at), None);
    up(&mut e, at);
    assert!(e.typing_layer().is_some(), "double click edits the words");
    e.on(plain(Key::Backspace), None);
    e.on(Input::Text("!".into()), None);
    e.on(esc(), None);
    assert_eq!(e.current_text(), Some("Hell!"));
}

#[test]
fn edit_text_from_the_layer_menu() {
    let (mut e, _d) = ed();
    e.open_image(picture(100, 60), None);
    e.set_tool(Some(Tool::Text));
    e.start_text_at((10.0, 10.0));
    e.on(Input::Text("Cat".into()), None);
    e.on(esc(), None);
    e.set_tool(Some(Tool::Brush));
    e.on(
        down((0.0, 0.0)),
        Some(Target::LayerMenu(1, LayerAction::EditText)),
    );
    assert_eq!(e.tool, Some(Tool::Text));
    e.on(Input::Text("s".into()), None);
    e.on(esc(), None);
    assert_eq!(e.current_text(), Some("Cats"));
}

#[test]
fn layer_position_typed_in() {
    let (mut e, _d) = ed();
    e.open_image(picture(30, 30), None);
    e.set_tool(Some(Tool::Select));
    type_in(&mut e, Control::LayerX, "25");
    type_in(&mut e, Control::LayerY, "-7");
    assert_eq!((layer(&e).x, layer(&e).y), (25, -7));
    e.undo();
    assert_eq!((layer(&e).x, layer(&e).y), (25, 0));
}

#[test]
fn brush_size_typed_in_exactly() {
    let (mut e, _d) = ed();
    e.open_image(picture(30, 30), None);
    e.set_tool(Some(Tool::Brush));
    type_in(&mut e, Control::Size, "40");
    assert_eq!(e.brush.size, 40.0);
    // Letters are ignored; Escape leaves it as it was.
    press(&mut e, Control::Size);
    e.on(Input::Text("9x".into()), None);
    e.on(esc(), None);
    assert_eq!(e.brush.size, 40.0);
    assert!(e.entering.is_none());
    e.set_tool(Some(Tool::Eraser));
    type_in(&mut e, Control::Size, "5");
    assert_eq!(e.eraser.size, 5.0);
    // Clicking elsewhere uses what was typed.
    press(&mut e, Control::Hardness);
    e.on(Input::Text("30".into()), None);
    e.on(down((0.0, 0.0)), Some(Target::Control(Control::Opacity)));
    assert!((e.eraser.hardness - 0.3).abs() < 1e-4);
}

#[test]
fn new_picture_of_a_chosen_size() {
    let (mut e, _d) = ed();
    e.on(down((0.0, 0.0)), Some(Target::Start(PicAction::New)));
    assert!(e.size_box.is_some());
    type_in(&mut e, Control::DialogWidth, "640");
    type_in(&mut e, Control::DialogHeight, "480");
    press(&mut e, Control::DialogCreate);
    let d = e.doc.as_ref().unwrap();
    assert_eq!((d.w, d.h), (640, 480));
    // With a picture open, the new one opens in its own drop.
    e.picture_action(PicAction::New);
    type_in(&mut e, Control::DialogWidth, "300");
    let fx = e.on(
        down((0.0, 0.0)),
        Some(Target::Control(Control::DialogCreate)),
    );
    assert_eq!(
        fx,
        vec![Effect::Spawn(vec!["--new".into(), "300x480".into()])]
    );
    assert_eq!(e.doc.as_ref().unwrap().w, 640, "this picture stays");
}

#[test]
fn open_picture_resized_or_canvas_changed() {
    let (mut e, _d) = ed();
    e.open_image(picture(100, 50), None);
    e.picture_action(PicAction::PictureSize);
    type_in(&mut e, Control::DialogWidth, "200");
    assert_eq!(e.size_box.unwrap().h, 100, "keeps the shape");
    press(&mut e, Control::DialogScale);
    let d = e.doc.as_ref().unwrap();
    assert_eq!((d.w, d.h, d.layers[0].image.w), (200, 100, 200));
    assert!(e.size_box.is_none());
    e.picture_action(PicAction::PictureSize);
    press(&mut e, Control::DialogLock);
    type_in(&mut e, Control::DialogHeight, "300");
    press(&mut e, Control::DialogCanvas);
    let d = e.doc.as_ref().unwrap();
    assert_eq!(
        (d.w, d.h, d.layers[0].image.h),
        (200, 300, 100),
        "canvas only"
    );
    e.undo();
    assert_eq!(e.doc.as_ref().unwrap().h, 100);
}
