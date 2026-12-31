//! A plugin process for `tests/process_plugin.rs`: one of each thing a plugin
//! does, driven by commands, so the host can be tested against a real process.

use sicompass_sdk::FfonElement;
use sicompass_sdk::canvas::{
    CanvasEvent, CanvasFrame, CanvasInput, CanvasSize, CanvasSpec, Sprite, SpriteSource,
};
use sicompass_sdk::plugin::{
    self, DashboardKind, Descriptor, Frame, Key, Plugin, PollResult, ProviderOp, host, license,
};

struct Fixture {
    path: String,
    greeting: Option<String>,
    note: String,
    child: Option<std::process::Child>,
    ops: Vec<ProviderOp>,
    rendering: Vec<String>,
    keys: u32,
    /// How long a canvas frame takes to draw.
    frame_delay: std::time::Duration,
    /// The canvas names another plugin's picture.
    foreign_asset: bool,
    /// The canvas's frames and keys so far, and its paused state.
    frames: u32,
    canvas_keys: u32,
    paused: bool,
}

/// A trash that is a folder: a test never reaches the real one.
struct Bin(std::path::PathBuf);

impl sicompass_sdk::file_job::FileDesk for Bin {
    fn trash(&self, path: &std::path::Path) -> Result<(), String> {
        let name = path.file_name().ok_or("no name")?;
        std::fs::rename(path, self.0.join(name)).map_err(|e| e.to_string())
    }
    fn restore(&self, path: &std::path::Path) -> Result<(), String> {
        let name = path.file_name().ok_or("no name")?;
        std::fs::rename(self.0.join(name), path).map_err(|e| e.to_string())
    }
}

impl Plugin for Fixture {
    fn new() -> Self {
        Fixture {
            path: "/".into(),
            greeting: None,
            note: String::new(),
            child: None,
            ops: Vec::new(),
            rendering: Vec::new(),
            keys: 0,
            frame_delay: std::time::Duration::ZERO,
            foreign_asset: false,
            frames: 0,
            canvas_keys: 0,
            paused: false,
        }
    }

    fn init(&mut self) {
        self.greeting = host::get_setting("greeting");
    }

    fn describe(&self) -> Descriptor {
        Descriptor {
            name: "fixture".into(),
            display_name: host::translate("fixture-name"),
            dashboard_kind: DashboardKind::Interactive,
            supports_config_files: true,
            ..Default::default()
        }
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![
            FfonElement::new_str(host::translate("fixture-hello")),
            FfonElement::new_str(format!(
                "greeting: {}",
                self.greeting.as_deref().unwrap_or("-")
            )),
            FfonElement::new_str(format!("note: {}", self.note)),
            FfonElement::new_str(format!(
                "storage: {}",
                plugin::storage_dir()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            )),
        ]
    }

    fn poll(&mut self) -> PollResult {
        // Rendering finishes in the next poll, the way a real one finishes on
        // a thread of its own.
        for url in self.rendering.drain(..) {
            host::page_rendered(&url, &[FfonElement::new_str(format!("rendered {url}"))]);
        }
        PollResult {
            at_root: self.path == "/",
            child_pid: self.child.as_ref().map(|c| c.id()),
            ..Default::default()
        }
    }

    fn current_path(&self) -> &str {
        &self.path
    }

    fn set_current_path(&mut self, p: &str) {
        self.path = p.to_owned();
    }

    fn on_setting_change(&mut self, key: &str, value: &str) {
        if key == "greeting" {
            self.greeting = Some(value.to_owned());
        }
    }

    fn execute_command(&mut self, cmd: &str, selection: &str) -> bool {
        match cmd {
            "jump" => self.path = "/elsewhere".into(),
            "boom" => panic!("the fixture was told to panic"),
            "hang" => std::thread::sleep(std::time::Duration::from_secs(60)),
            "canvas-slow" => self.frame_delay = std::time::Duration::from_millis(300),
            "canvas-hang" => self.frame_delay = std::time::Duration::from_secs(60),
            "canvas-foreign" => self.foreign_asset = true,
            "print" => println!("this must not reach the channel"),
            "token" => self.note = license::token(selection).unwrap_or_else(|| "none".into()),
            "spawn-child" => {
                self.child = plugin::command("sleep").arg("30").spawn().ok();
            }
            "write-storage" => {
                let dir = plugin::storage_dir().expect("storage was granted");
                std::fs::write(dir.join("written.txt"), selection).unwrap();
            }
            "edit" => self.ops.push(ProviderOp {
                command: "edit".into(),
                payload: plugin::encode_one(&FfonElement::new_str(selection)),
                label: format!("edit {selection}"),
            }),
            _ => return false,
        }
        true
    }

    fn render_url(&mut self, url: &str) -> bool {
        if url.contains("decline") {
            return false;
        }
        self.rendering.push(url.to_owned());
        true
    }

    fn cannot_add_here(&mut self) -> Option<String> {
        (self.path == "/full").then(|| "nothing fits in /full".to_owned())
    }

    /// Two names below the current path, so the host sees a walk end.
    fn extended_search(&self) -> Option<plugin::ExtendedSearch> {
        let root = self.path.trim_end_matches('/').to_owned();
        Some(Box::new(move |found| {
            for name in ["deep", "deeper"] {
                let item = plugin::SearchResult {
                    label: format!("- {name}"),
                    breadcrumb: "sub > ".into(),
                    nav_path: format!("{root}/sub/{name}"),
                };
                if !found(item) {
                    break;
                }
            }
            true
        }))
    }

    fn visual_here(&self) -> bool {
        self.path == "/docs"
    }

    fn visual_begin(&mut self) -> Result<(), String> {
        self.note = "begin".into();
        Ok(())
    }

    fn visual_end(&mut self) -> Result<(), String> {
        if self.path == "/full" {
            return Err("nothing fits in /full".into());
        }
        self.note += " end";
        Ok(())
    }

    fn paste_rows(&mut self, after: &str, rows: &[FfonElement]) -> Result<(), String> {
        self.note += &format!(" {} after {after}", rows.len());
        Ok(())
    }

    fn trash_here(&self) -> bool {
        self.path == "/trash"
    }

    fn file_of(&self, row: &str) -> Option<String> {
        let trashed = plugin::desktop::trashed().ok()?;
        trashed.into_iter().find(|i| i.name == row).map(|i| i.file)
    }

    fn file_desk(&self) -> Option<Box<dyn sicompass_sdk::file_job::FileDesk>> {
        Some(Box::new(Bin(plugin::storage_dir()?)))
    }

    /// One program and one line run before, named after the current path so
    /// the host is seen asking the live plugin.
    fn completions(&mut self) -> plugin::Completions {
        let item = |s: String| plugin::ListItem {
            label: s.clone(),
            data: s,
        };
        plugin::Completions {
            words: vec![item("echo".into())],
            lines: vec![item(format!("ls {}", self.path))],
        }
    }
    fn take_timeline_entries(&mut self) -> Vec<ProviderOp> {
        std::mem::take(&mut self.ops)
    }

    fn undo(&mut self, entry: &ProviderOp) -> Result<(), String> {
        self.note = format!("undid {}", entry.label);
        Ok(())
    }

    fn load_config(&mut self, contents: &[u8]) -> bool {
        self.note = String::from_utf8_lossy(contents).into_owned();
        true
    }

    fn save_config(&self) -> Option<Vec<u8>> {
        Some(format!("saved {}", self.note).into_bytes())
    }

    fn dashboard_render(&mut self, cols: u16, rows: u16) -> Frame {
        let mut f = plugin::blank_frame(cols, rows);
        plugin::write_str(&mut f, 0, 0, &format!("keys {}", self.keys), 0xFFFF_FFFF);
        f.cursor = Some((0, 0));
        f
    }

    fn dashboard_key(&mut self, _key: Key) -> bool {
        self.keys += 1;
        true
    }

    fn canvas_spec(&mut self) -> Option<CanvasSpec> {
        let picture = if self.foreign_asset {
            "asset:someone-else/dot.png"
        } else {
            "asset:fixture/dot.png"
        };
        Some(CanvasSpec {
            size: CanvasSize::Fit {
                width: 320.0,
                height: 180.0,
            },
            sprites: vec![
                Sprite {
                    id: 1,
                    source: SpriteSource::Rgba {
                        width: 1,
                        height: 1,
                        pixels: vec![255, 0, 0, 255],
                    },
                },
                Sprite {
                    id: 2,
                    source: SpriteSource::Asset(picture.into()),
                },
            ],
            sounds: Vec::new(),
            smooth: false,
            description: "fixture canvas".into(),
        })
    }

    /// A box, and in words what it has been told: how many frames and keys, and
    /// the time it was handed. Escape pauses it, which makes its frames idle.
    fn canvas_frame(&mut self, input: CanvasInput) -> CanvasFrame {
        std::thread::sleep(self.frame_delay);
        self.frames += 1;
        for event in &input.events {
            if let CanvasEvent::KeyDown { key, .. } = event {
                self.canvas_keys += 1;
                if *key == sicompass_sdk::DashboardKeysym::Escape {
                    self.paused = !self.paused;
                }
            }
        }
        let mut frame = CanvasFrame::default();
        frame
            .clear(0x000000FF)
            .rect(10.0, 10.0, 20.0, 20.0, 0xFFFFFFFF);
        frame.description = Some(format!(
            "frame {} keys {} dt {}",
            self.frames, self.canvas_keys, input.dt_ms
        ));
        frame.idle = self.paused;
        frame
    }

    fn cleanup(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

sicompass_sdk::plugin::main!(Fixture);
