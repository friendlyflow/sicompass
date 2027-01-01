use sicompass_sdk::ffon::FfonElement;
use sicompass_sdk::localize;
use sicompass_sdk::provider::Provider;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

// ---------------------------------------------------------------------------
// Assets
// ---------------------------------------------------------------------------

/// The two files the tutorial shows off, compiled in from this crate's own
/// `assets/` directory.
///
/// They used to be loose files under the repository's top-level `assets/` tree,
/// found at runtime. That meant five hand-maintained packaging lists had to agree
/// about shipping them, and when they did not, nothing failed at build time: the
/// release archives shipped no assets at all for a long while and nobody noticed.
/// Compiled in, they travel wherever the binary does, like the shaders and fonts.
const TEXTURE_JPG: &[u8] = include_bytes!("../assets/texture.jpg");
const FFON_JSON: &[u8] = include_bytes!("../assets/ffon.json");

/// What the FFON tree actually carries. The host resolves these through the SDK's
/// asset registry, which [`register`] populates.
const TEXTURE_URI: &str = "asset:tutorial/texture.jpg";
const FFON_URI: &str = "asset:tutorial/ffon.json";
const SITE_JSON: &[u8] = include_bytes!("../assets/site.json");
const CLIP_MP4: &[u8] = include_bytes!("../assets/clip.mp4");
const PHOTOS: [&[u8]; 6] = [
    include_bytes!("../assets/photo-1.jpg"),
    include_bytes!("../assets/photo-2.jpg"),
    include_bytes!("../assets/photo-3.jpg"),
    include_bytes!("../assets/photo-4.jpg"),
    include_bytes!("../assets/photo-5.jpg"),
    include_bytes!("../assets/photo-6.jpg"),
];
const SITE_URI: &str = "asset:tutorial/site.json";

/// Register this crate's translation bundles with the SDK localizer.
/// Idempotent.
pub fn register_translations() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let _ = localize::register_bundle("en-US", include_str!("../locales/en-US.ftl"));
        let _ = localize::register_bundle("nl-BE", include_str!("../locales/nl-BE.ftl"));
        let _ = localize::register_bundle("fr-BE", include_str!("../locales/fr-BE.ftl"));
        let _ = localize::register_bundle("de-BE", include_str!("../locales/de-BE.ftl"));
    });
}

// ---------------------------------------------------------------------------
// Tutorial content tree
// ---------------------------------------------------------------------------

/// A node in the tutorial content tree.
enum Node {
    Leaf(&'static str),
    Branch {
        key: &'static str,
        children: &'static [Node],
    },
    /// One leaf per installed plugin, in the plugin's own words (see
    /// [`installed_program_leaves`]).
    InstalledPrograms,
}

use Node::{Branch, InstalledPrograms, Leaf};

fn lorem_ipsum() -> &'static str {
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut \
     labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco \
     laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in \
     voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat \
     cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum. \
     Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque \
     laudantium. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor \
     incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
     exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor \
     in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur \
     sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est \
     laborum. Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium \
     doloremque laudantium. \
     Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut \
     labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco \
     laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in \
     voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat \
     cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum. \
     Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque \
     laudantium. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor \
     incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
     exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor \
     in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur \
     sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est \
     laborum. Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium \
     doloremque laudantium. \
     Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut \
     labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco \
     laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in \
     voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat \
     cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum. \
     Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque \
     laudantium. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor \
     incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
     exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor \
     in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur \
     sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est \
     laborum. Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium \
     doloremque laudantium. \
     Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut \
     labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco \
     laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in \
     voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat \
     cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum. \
     Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque \
     laudantium. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor \
     incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
     exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor \
     in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur \
     sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est \
     laborum. Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium \
     doloremque laudantium."
}

// The tutorial is intentionally short and guided. It teaches the core of using
// Sicompass by doing, keeps a single keyboard-shortcut reference, gives one
// short leaf per program, and points to the repo/SDK for plugin development
// rather than inlining a manual. See docs/tutorial-guidelines.md.
//
// Section headings use `tutorial-sec-*` keys, content leaves use semantic keys
// per section. Asset paths (TEXTURE_JPG, FFON_JSON) and the lorem-ipsum block
// are substituted at runtime by `apply_asset_placeholders`.

/// The stylesheet of the styled lists section. A list takes the classes of the row
/// it belongs to, which is what `ul.warm` and the others find.
const STYLE_CSS: &str = "<style>
    ul.warm li { color: #ffddaa; background: #3a2417 }
    ul.warm li:focus { background: #7a4a22 }
    ul.cards li { padding: 8px 12px; margin: 6px 0; border: 1px solid #667788; border-radius: 8px }
    ul.cards li:focus { background: #2a4a6a }
    .hot { color: #ff9966 }
    .done { color: #88aa88 }
    .urgent { color: #ff9966; font-weight: bold }
    ul.markers li:focus { background: #553377 }
    ul.markers li::marker { color: #ffaa00 }
    ul.wide { max-width: none }
</style>";

/// The grid of photos, which only its own section holds, since a stylesheet covers the
/// list it is in and everything below.
const GRID_CSS: &str = "<style>
    .photos { display: grid; grid-template-columns: repeat(3, 1fr); gap: 15px }
    .photos img { aspect-ratio: 1; object-fit: cover; border-radius: 6px }
</style>";

/// The moving examples: dots in a wave, a card that glows, a square that turns, and a
/// card that grows when the cursor comes. Only colours, opacity and transforms move, so
/// the rows and what the screen reader says stay as they are.
const MOTION_CSS: &str = "<style>
    @keyframes wave { from { transform: translateY(6px) } to { transform: translateY(-6px) } }
    .dots { display: flex; gap: 10px; padding: 10px 0 }
    .dot { width: 14px; height: 14px; border-radius: 7px; animation: wave 1.2s ease-in-out infinite alternate }
    .d1 { background: #e06c75 }
    .d2 { background: #e5c07b; animation-delay: 150ms }
    .d3 { background: #98c379; animation-delay: 300ms }
    .d4 { background: #61afef; animation-delay: 450ms }
    .d5 { background: #c678dd; animation-delay: 600ms }
    @keyframes glow { from { background: #1f3a5f } to { background: #4a2a6a } }
    .glow { color: #ffffff; padding: 10px 14px; border-radius: 8px; animation: glow 4s ease-in-out infinite alternate }
    @keyframes spin { to { transform: rotate(1turn) } }
    .turn { display: flex; gap: 14px }
    .square { width: 20px; height: 20px; border-radius: 4px; background: #61afef; animation: spin 3s linear infinite }
    .grow { margin: 0 12px; padding: 10px 14px; border-radius: 8px; color: #ffffff; background: #263238; transition: transform 250ms ease-out, background-color 250ms }
    li:focus .grow { transform: scale(1.03); background: #2a4a6a }
</style>";

static SECTIONS: &[Node] = &[
    // 1. Getting started: a guided do-and-confirm path. Each step asks for one
    //    keypress and relies on the screen-reader announcement as confirmation.
    Branch {
        key: "tutorial-sec-getting-started",
        children: &[
            Leaf("tutorial-gs-intro"),
            Leaf("tutorial-gs-moved"),
            Branch {
                key: "tutorial-gs-step",
                children: &[Leaf("tutorial-gs-inside"), Leaf("tutorial-gs-back")],
            },
            Leaf("tutorial-gs-checkbox-intro"),
            Leaf("tutorial-gs-checkbox"),
            Leaf("tutorial-gs-input-intro"),
            Leaf("tutorial-gs-input"),
            Leaf("tutorial-gs-modes"),
            Leaf("tutorial-gs-done"),
        ],
    },
    // 2. Shortcuts at a glance: the single source for every key, grouped by mode.
    //    Every leaf leads with the key so the screen reader speaks it first.
    Branch {
        key: "tutorial-sec-shortcuts",
        children: &[
            Leaf("tutorial-sc-intro"),
            Branch {
                key: "tutorial-sc-general",
                children: &[
                    Leaf("tutorial-sc-gen-updown"),
                    Leaf("tutorial-sc-gen-rightleft"),
                    Leaf("tutorial-sc-gen-enter"),
                    Leaf("tutorial-sc-gen-in-element"),
                    Leaf("tutorial-sc-gen-escape"),
                    Leaf("tutorial-sc-gen-page"),
                    Leaf("tutorial-sc-gen-f5"),
                    Leaf("tutorial-sc-gen-whereami"),
                    Leaf("tutorial-sc-gen-meta"),
                    Leaf("tutorial-sc-gen-keys"),
                    Leaf("tutorial-sc-gen-modes"),
                    Leaf("tutorial-sc-gen-dashboard"),
                    Leaf("tutorial-sc-gen-bookmark"),
                    Leaf("tutorial-sc-gen-insert"),
                ],
            },
            Branch {
                key: "tutorial-sc-insert",
                children: &[
                    Leaf("tutorial-sc-in-i"),
                    Leaf("tutorial-sc-in-a"),
                    Leaf("tutorial-sc-in-enter"),
                    Leaf("tutorial-sc-in-typing"),
                    Leaf("tutorial-sc-in-backspace"),
                    Leaf("tutorial-sc-in-delete"),
                    Leaf("tutorial-sc-in-newline"),
                    Leaf("tutorial-sc-in-tab"),
                    Leaf("tutorial-sc-in-ctrlcolon"),
                    Leaf("tutorial-sc-in-move"),
                    Leaf("tutorial-sc-in-select"),
                    Leaf("tutorial-sc-in-scroll"),
                    Leaf("tutorial-sc-in-chain"),
                ],
            },
            Branch {
                key: "tutorial-sc-command",
                children: &[
                    Leaf("tutorial-sc-cmd-colon"),
                    Leaf("tutorial-sc-cmd-f"),
                    Leaf("tutorial-sc-cmd-manual"),
                    Leaf("tutorial-sc-cmd-ctrlf"),
                    Leaf("tutorial-sc-cmd-lineends"),
                    Leaf("tutorial-sc-cmd-scroll"),
                    Leaf("tutorial-sc-cmd-history"),
                ],
            },
            Branch {
                key: "tutorial-sc-tabs",
                children: &[
                    Leaf("tutorial-sc-tab-new"),
                    Leaf("tutorial-sc-tab-mru"),
                    Leaf("tutorial-sc-tab-number"),
                    Leaf("tutorial-sc-tab-palette"),
                    Leaf("tutorial-sc-tab-goto"),
                    Leaf("tutorial-sc-tab-controls"),
                ],
            },
            Branch {
                key: "tutorial-sc-files",
                children: &[
                    Leaf("tutorial-sc-file-undo"),
                    Leaf("tutorial-sc-file-clipboard"),
                    Leaf("tutorial-sc-file-buffers"),
                    Leaf("tutorial-sc-file-visual"),
                    Leaf("tutorial-sc-file-revert"),
                    Leaf("tutorial-sc-file-save"),
                    Leaf("tutorial-sc-file-update"),
                ],
            },
        ],
    },
    // 2b. Mouse and touch: hands-on, every gesture leads its line. The keys stay
    //     the way in, this is for those who also have a pointer.
    Branch {
        key: "tutorial-sec-pointer",
        children: &[
            Leaf("tutorial-pt-intro"),
            Leaf("tutorial-pt-click"),
            Leaf("tutorial-pt-checkbox"),
            Leaf("tutorial-pt-button-how"),
            Leaf("tutorial-pt-button"),
            Leaf("tutorial-pt-open-how"),
            Branch {
                key: "tutorial-pt-open",
                children: &[Leaf("tutorial-pt-inside")],
            },
            Leaf("tutorial-pt-field-how"),
            Leaf("tutorial-pt-field"),
            Leaf("tutorial-pt-field-keep"),
            Leaf("tutorial-pt-right"),
            Leaf("tutorial-pt-swipe"),
            Leaf("tutorial-pt-wheel"),
            Leaf("tutorial-pt-touchpad"),
            Leaf("tutorial-pt-touch"),
            Leaf("tutorial-pt-several"),
            Leaf("tutorial-pt-terminal"),
            Leaf("tutorial-pt-done"),
        ],
    },
    // 3. How it works: the mental model, lean. No key dumps (those live above).
    Branch {
        key: "tutorial-sec-how-it-works",
        children: &[
            Leaf("tutorial-hiw-tree"),
            Leaf("tutorial-hiw-programs"),
            Leaf("tutorial-hiw-modes"),
            Leaf("tutorial-hiw-editing"),
            Leaf("tutorial-hiw-undo"),
            Leaf("tutorial-hiw-undo-caveats"),
            Leaf("tutorial-hiw-accessibility"),
        ],
    },
    // 4. The programs: the installed plugins describe themselves, then the two
    //    that ship with the app.
    Branch {
        key: "tutorial-sec-programs",
        children: &[
            Leaf("tutorial-prog-intro"),
            InstalledPrograms,
            Leaf("tutorial-prog-store"),
            Leaf("tutorial-prog-settings"),
        ],
    },
    // 5. Interactive playground: hands-on element types. Asset placeholders are
    //    filled in at runtime by TutorialProvider.
    Branch {
        key: "tutorial-sec-playground",
        children: &[
            Leaf("tutorial-play-intro"),
            Leaf("tutorial-play-marks"),
            Leaf("tutorial-play-checkbox"),
            Leaf("tutorial-play-button"),
            Leaf("tutorial-play-input"),
            Leaf("tutorial-play-input-after"),
            Leaf("tutorial-play-radio-intro"),
            Branch {
                key: "tutorial-play-radio",
                children: &[
                    Leaf("tutorial-play-radio-blue"),
                    Leaf("tutorial-play-radio-green"),
                    Leaf("tutorial-play-radio-red"),
                ],
            },
            Leaf("tutorial-play-image-intro"),
            Leaf("tutorial-play-image"),
            // A navigable Obj (empty children) whose key carries the <link> tag.
            // Pressing Enter lazy-loads the linked file's contents as children
            // (see resolve_link_to_elements). A Str leaf would not be navigable.
            Branch {
                key: "tutorial-play-link",
                children: &[],
            },
            Branch {
                key: "tutorial-play-in-element",
                children: &[
                    Leaf("tutorial-nav-landing"),
                    Leaf("tutorial-nav-links-how"),
                    Leaf("tutorial-nav-links"),
                    Leaf("tutorial-nav-buttons-how"),
                    Leaf("tutorial-nav-buttons"),
                    Leaf("tutorial-nav-lines-how"),
                    Leaf("tutorial-nav-lines"),
                    Leaf("tutorial-nav-done"),
                ],
            },
            Branch {
                key: "tutorial-play-style",
                children: &[
                    Leaf(STYLE_CSS),
                    Leaf("tutorial-style-intro"),
                    Branch {
                        key: "tutorial-style-warm",
                        children: &[
                            Leaf("tutorial-style-warm-text"),
                            Leaf("tutorial-style-warm-more"),
                            Leaf(
                                "ul.warm li { color: #ffddaa } ul.warm li:focus { background: #7a4a22 }",
                            ),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-cards",
                        children: &[
                            Leaf("tutorial-style-cards-one"),
                            Leaf("tutorial-style-cards-two"),
                            Leaf(
                                "ul.cards li { padding: 8px 12px } ul.cards li { border: 1px solid #667788 } ul.cards li { border-radius: 8px }",
                            ),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-headings",
                        children: &[
                            Leaf("tutorial-style-h1"),
                            Leaf("tutorial-style-h2"),
                            Leaf("tutorial-style-inline"),
                            Leaf("tutorial-style-headings-how"),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-classes",
                        children: &[
                            Leaf("tutorial-style-done"),
                            Leaf("tutorial-style-urgent"),
                            Leaf(".done { color: #88aa88 } .urgent { color: #ff9966 }"),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-focus",
                        children: &[
                            Leaf("tutorial-style-focus-text"),
                            Leaf("tutorial-style-marker-text"),
                            Leaf(
                                "ul.markers li:focus { background: #553377 } ul.markers li::marker { color: #ffaa00 }",
                            ),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-wide",
                        children: &[
                            Leaf("tutorial-style-wide-text"),
                            Leaf("ul.wide { max-width: none }"),
                        ],
                    },
                    Branch {
                        key: "tutorial-style-site",
                        children: &[],
                    },
                    Leaf("tutorial-style-yours"),
                ],
            },
            Branch {
                key: "tutorial-play-grid",
                children: &[
                    Leaf(GRID_CSS),
                    Leaf("tutorial-grid-intro"),
                    Leaf("tutorial-grid-photos"),
                    Leaf("tutorial-grid-keys"),
                    Leaf("tutorial-grid-css"),
                    Leaf("tutorial-grid-more"),
                ],
            },
            Branch {
                key: "tutorial-play-motion",
                children: &[
                    Leaf(MOTION_CSS),
                    Leaf("tutorial-motion-intro"),
                    Leaf("tutorial-motion-wave"),
                    Leaf("tutorial-motion-glow"),
                    Leaf("tutorial-motion-spin"),
                    Leaf("tutorial-motion-grow"),
                    Leaf("tutorial-motion-css"),
                    Leaf("tutorial-motion-reduce"),
                ],
            },
            Branch {
                key: "tutorial-play-video",
                children: &[
                    Leaf("tutorial-video-intro"),
                    Leaf("tutorial-video-clip"),
                    Leaf("tutorial-video-keys"),
                ],
            },
            Leaf("tutorial-play-scroll"),
            Leaf("tutorial-play-lorem"),
            // The same passage as an input: practice for moving through and editing
            // a value longer than the window.
            Leaf("tutorial-play-lorem-input"),
        ],
    },
    // 6. Settings and config.
    Branch {
        key: "tutorial-sec-config",
        children: &[
            Leaf("tutorial-cfg-file"),
            Leaf("tutorial-cfg-logs"),
            Leaf("tutorial-cfg-settings"),
            Leaf("tutorial-cfg-saveload"),
            Leaf("tutorial-cfg-updates"),
        ],
    },
    // 7. Extending Sicompass: a pointer to the real docs, not an inline manual.
    Branch {
        key: "tutorial-sec-extending",
        children: &[Leaf("tutorial-ext-build"), Leaf("tutorial-ext-docs")],
    },
];

// ---------------------------------------------------------------------------
// Navigation helper
// ---------------------------------------------------------------------------

/// Returns the children slice for `path_parts` within `nodes`, or `None` if not found.
fn get_children_at_path<'a>(nodes: &'a [Node], path_parts: &[&str]) -> Option<&'a [Node]> {
    if path_parts.is_empty() {
        return Some(nodes);
    }
    let (head, rest) = (&path_parts[0], &path_parts[1..]);
    for node in nodes {
        if let Node::Branch { key, children } = node {
            // Path segments are the *stripped* display text of an Obj key (the
            // app pushes `tags::strip_display(&o.key)` on navigation). The `key`
            // here is a Fluent message ID, so we translate it through the same
            // chain `node_to_ffon` uses, then strip display tags. Otherwise the
            // recorded path can never resolve back to the branch.
            let translated = translate_node_string(key);
            if sicompass_sdk::tags::strip_display(&translated) == **head {
                return get_children_at_path(children, rest);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Convert static tree to FfonElement vec, substituting asset URIs
// ---------------------------------------------------------------------------

/// Append what `node` renders as to `out`: one element, or for
/// [`Node::InstalledPrograms`] one per leaf.
fn push_ffon(node: &Node, plugins_dir: &PluginDirs, out: &mut Vec<FfonElement>) {
    match node {
        Node::Leaf(s) => {
            // Resolve the translation key first, then run asset-placeholder
            // substitution on the resolved value (sentinels like __TEXTURE_JPG__
            // live in the FTL value).
            let translated = translate_node_string(s);
            out.push(FfonElement::Str(apply_asset_placeholders(&translated)));
        }
        Node::Branch { key, children } => {
            let translated = translate_node_string(key);
            let resolved_key = apply_asset_placeholders(&translated);
            let mut obj = FfonElement::new_obj(resolved_key);
            obj.as_obj_mut()
                .unwrap()
                .children
                .extend(nodes_to_ffon(children, plugins_dir));
            out.push(obj);
        }
        Node::InstalledPrograms => out.extend(
            installed_program_leaves(plugins_dir)
                .into_iter()
                .map(FfonElement::Str),
        ),
    }
}

/// Resolve a SECTIONS node string through the localizer. Strings that look like
/// Fluent message IDs (alphanumeric + hyphens, no whitespace or other special
/// chars) are routed through `t()`; everything else is returned as-is.
fn translate_node_string(s: &str) -> String {
    register_translations();
    let looks_like_key = !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !looks_like_key {
        return s.to_owned();
    }
    let resolved = localize::t(s);
    if resolved == s {
        // Unknown key — leave the literal in place so a missed entry shows up
        // loudly rather than silently.
        s.to_owned()
    } else {
        resolved
    }
}

fn apply_asset_placeholders(s: &str) -> String {
    // Substring substitution (not whole-value), so a localized leaf can wrap an
    // asset in prefix/suffix text, e.g. "caption: __TEXTURE_JPG__ end". The
    // screen reader then reads the prefix, the image, and the suffix in order,
    // which is why the image example carries surrounding text.
    s.replace("__TEXTURE_JPG__", &format!("<image>{TEXTURE_URI}</image>"))
        .replace("__FFON_JSON__", &format!("<link>{FFON_URI}</link>"))
        .replace("__SITE_JSON__", &format!("<link>{SITE_URI}</link>"))
        .replace("__LOREM_IPSUM__", lorem_ipsum())
}

fn nodes_to_ffon(nodes: &[Node], plugins_dir: &PluginDirs) -> Vec<FfonElement> {
    let mut out = Vec::new();
    for node in nodes {
        push_ffon(node, plugins_dir, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------
// The installed plugins, in their own words
// ---------------------------------------------------------------------------

/// The programs section's leaves for the plugins installed under `plugins_dir`,
/// sorted by display name.
///
/// Each plugin writes its own tutorial text, in its own `locales/<lang>.ftl`:
/// `<name>-tutorial`, then optionally `<name>-tutorial-2`, `-3` and so on, read
/// until one is missing. A plugin without them gets one leaf made of its display
/// name and its `<name>-description`, and a plugin with neither is left out.
///
/// The files are read from disk, not through the plugin, so this works where no
/// plugin can run (the desicompass superkey) and for plugins that are installed
/// but switched off. With nothing installed, one leaf points to the Store.
fn installed_program_leaves(plugins_dir: &PluginDirs) -> Vec<String> {
    let mut programs: Vec<(String, Vec<String>)> = plugins_dir
        .discover()
        .into_iter()
        .filter_map(|(dir, _, manifest)| {
            let manifest = manifest.ok()?;
            let name = manifest.name;
            // A refused locale file just leaves its ids unresolved, so the
            // plugin falls through to being left out.
            sicompass_sdk::installed_plugins::register_locales(&name, &dir);
            let display_name =
                localize::try_t(&format!("{name}-display-name")).unwrap_or(manifest.display_name);
            let mut leaves: Vec<String> = localize::try_t(&format!("{name}-tutorial"))
                .into_iter()
                .chain((2..).map_while(|n| localize::try_t(&format!("{name}-tutorial-{n}"))))
                .collect();
            if leaves.is_empty() {
                let description = localize::try_t(&format!("{name}-description"))?;
                leaves.push(format!("{}: {description}", capitalized(&display_name)));
            }
            Some((display_name.to_lowercase(), leaves))
        })
        .collect();
    if programs.is_empty() {
        return vec![translate_node_string("tutorial-prog-none")];
    }
    programs.sort();
    programs
        .into_iter()
        .flat_map(|(_, leaves)| leaves)
        .collect()
}

/// Where the installed plugins are: the folders this computer's configuration
/// provides (`SICOMPASS_PLUGIN_PATH`), then the user's plugins folder.
#[derive(Debug, Clone, Default)]
struct PluginDirs {
    system: Vec<PathBuf>,
    user: Option<PathBuf>,
}

impl PluginDirs {
    /// One per plugin name, the one the app runs
    /// ([`sicompass_sdk::installed_plugins::discover_all`]).
    fn discover(&self) -> Vec<sicompass_sdk::installed_plugins::Discovered> {
        sicompass_sdk::installed_plugins::discover_all_in(&self.system, self.user.as_deref())
    }

    fn folders(&self) -> impl Iterator<Item = &Path> {
        self.system
            .iter()
            .map(PathBuf::as_path)
            .chain(self.user.as_deref())
    }
}

/// What the programs section was built from: each entry of the plugins
/// folders, with when its `plugin.json` and its `locales/` last changed. Cheap
/// enough to read every second, and an install or an uninstall changes it.
type PluginsFingerprint = Vec<(PathBuf, Option<SystemTime>, Option<SystemTime>)>;

fn plugins_fingerprint(plugins_dir: &PluginDirs) -> PluginsFingerprint {
    let modified = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut fingerprint: PluginsFingerprint = plugins_dir
        .folders()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|entries| entries.flatten())
        .map(|e| {
            let dir = e.path();
            let manifest = modified(dir.join("plugin.json"));
            let locales = modified(dir.join(sicompass_sdk::installed_plugins::LOCALE_SUBDIR));
            (dir, manifest, locales)
        })
        .collect();
    fingerprint.sort();
    fingerprint
}

/// How often [`TutorialProvider::tick`] looks at the plugins folder while the
/// programs section is on screen.
const PROGRAMS_CHECK_INTERVAL: Duration = Duration::from_secs(1);

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------
// TutorialProvider
// ---------------------------------------------------------------------------

/// The tutorial provider: a short, guided, read-only introduction to Sicompass.
///
/// Carries no asset paths: the two files it shows are compiled in and named by the
/// constant `asset:` URIs above. The one thing it reads from outside is the
/// plugins folder, for the programs section.
pub struct TutorialProvider {
    current_path: String,
    /// Where the installed plugins are, whose own text fills the programs
    /// section.
    plugins_dir: PluginDirs,
    /// The plugins folder as it was when the programs section was last built,
    /// and when `tick` last compared it with the folder now.
    programs_built_from: Option<PluginsFingerprint>,
    programs_checked: Option<Instant>,
    /// A one-shot screen-reader announcement, drained by `take_error`. The demo
    /// button in the playground sets this so activating it confirms with a short
    /// spoken line instead of silently re-fetching the list.
    pending_announce: Option<String>,
}

impl Default for TutorialProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl TutorialProvider {
    /// The tutorial for this machine's installed plugins: the ones its
    /// configuration provides ([`sicompass_sdk::platform::system_plugin_dirs`])
    /// and the user's ([`sicompass_sdk::platform::plugins_dir`]).
    pub fn new() -> Self {
        Self::with_plugin_dirs(
            sicompass_sdk::platform::system_plugin_dirs(),
            sicompass_sdk::platform::plugins_dir(),
        )
    }

    /// The tutorial for the plugins installed under `plugins_dir`, and none
    /// provided by the configuration. `None` lists none.
    pub fn with_plugins_dir(plugins_dir: Option<PathBuf>) -> Self {
        Self::with_plugin_dirs(Vec::new(), plugins_dir)
    }

    /// The tutorial for the plugins in the `system` folders, then in `user`.
    pub fn with_plugin_dirs(system: Vec<PathBuf>, user: Option<PathBuf>) -> Self {
        TutorialProvider {
            current_path: "/".to_owned(),
            plugins_dir: PluginDirs { system, user },
            programs_built_from: None,
            programs_checked: None,
            pending_announce: None,
        }
    }

    /// Whether the list on screen is the programs section itself. An embedder
    /// that keeps its own copy of the tutorial's rows (the desicompass superkey)
    /// asks this tutorial for that section instead, since its rows follow the
    /// plugins folder rather than anything the user edits.
    pub fn in_programs_section(&self) -> bool {
        let programs = translate_node_string("tutorial-sec-programs");
        self.path_parts() == [sicompass_sdk::tags::strip_display(&programs)]
    }

    fn path_parts(&self) -> Vec<&str> {
        if self.current_path == "/" {
            vec![]
        } else {
            self.current_path
                .split('/')
                .filter(|s| !s.is_empty())
                .collect()
        }
    }
}

impl Provider for TutorialProvider {
    fn name(&self) -> &str {
        "tutorial"
    }

    /// Every string here is written by this crate.
    fn markup(&self) -> bool {
        true
    }

    fn display_name(&self) -> String {
        register_translations();
        localize::t("tutorial-display-name")
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        // The root's rows carry every section's, the programs section's included.
        if self.current_path == "/" || self.in_programs_section() {
            self.programs_built_from = Some(plugins_fingerprint(&self.plugins_dir));
        }
        let parts = self.path_parts();
        match get_children_at_path(SECTIONS, &parts) {
            Some(nodes) => nodes_to_ffon(nodes, &self.plugins_dir),
            None => vec![],
        }
    }

    /// While the programs section is on screen, notice a plugin being installed
    /// or removed, and have the section read again.
    ///
    /// The section's rows arrive with the rest of the tree when the tutorial is
    /// first fetched, and the renderer walks into rows it already has without
    /// asking again, so without this a plugin installed from the Store would
    /// only appear after a restart. Only the programs section is refreshed: a
    /// refresh replaces the level on screen, and every other level holds what
    /// the user ticked and typed.
    fn tick(&mut self) -> bool {
        if !self.in_programs_section()
            || self
                .programs_checked
                .is_some_and(|t| t.elapsed() < PROGRAMS_CHECK_INTERVAL)
        {
            return false;
        }
        self.programs_checked = Some(Instant::now());
        self.programs_built_from.as_ref() != Some(&plugins_fingerprint(&self.plugins_dir))
    }

    fn push_path(&mut self, segment: &str) {
        if self.current_path == "/" {
            self.current_path = format!("/{segment}");
        } else {
            self.current_path.push('/');
            self.current_path.push_str(segment);
        }
    }

    fn pop_path(&mut self) {
        if let Some(slash) = self.current_path.rfind('/') {
            if slash == 0 {
                self.current_path = "/".to_owned();
            } else {
                self.current_path.truncate(slash);
            }
        }
    }

    fn current_path(&self) -> &str {
        &self.current_path
    }

    fn set_current_path(&mut self, path: &str) {
        self.current_path = path.to_owned();
    }

    /// The tutorial is read-only, so its only button (the playground demo) has no
    /// real action. Instead of letting the generic press path silently re-fetch
    /// the list, confirm with a short spoken line so activating it has a clear,
    /// expected outcome.
    fn on_button_press(&mut self, function_name: &str) {
        register_translations();
        // The two buttons of the element mode example say which one was pressed.
        let key = match function_name {
            "first" => "tutorial-nav-button-first-pressed",
            "second" => "tutorial-nav-button-second-pressed",
            _ => "tutorial-play-button-pressed",
        };
        self.pending_announce = Some(localize::t(key));
    }

    fn take_error(&mut self) -> Option<String> {
        self.pending_announce.take()
    }
}

// ---------------------------------------------------------------------------
// SDK registration
// ---------------------------------------------------------------------------

/// Register the tutorial with the SDK factory and manifest registries.
pub fn register() {
    // Publish the assets before the factory, so a provider built by the very next
    // line already resolves. `register_bytes` overwrites, so calling this twice
    // (which the tests do) is harmless.
    sicompass_sdk::assets::register_bytes("tutorial", "texture.jpg", TEXTURE_JPG);
    sicompass_sdk::assets::register_bytes("tutorial", "ffon.json", FFON_JSON);
    sicompass_sdk::assets::register_bytes("tutorial", "site.json", SITE_JSON);
    sicompass_sdk::assets::register_bytes("tutorial", "clip.mp4", CLIP_MP4);
    for (n, bytes) in PHOTOS.iter().enumerate() {
        sicompass_sdk::assets::register_bytes("tutorial", &format!("photo-{}.jpg", n + 1), bytes);
    }

    sicompass_sdk::register_provider_factory("tutorial", || Box::new(TutorialProvider::new()));
    sicompass_sdk::register_builtin_manifest(
        sicompass_sdk::BuiltinManifest::new("tutorial", "tutorial").enable_by_default(),
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The tutorial with no plugins installed, so no test reads the real
    /// plugins folder. The programs tests below install their own.
    fn provider() -> TutorialProvider {
        TutorialProvider::with_plugins_dir(None)
    }

    #[test]
    fn the_embedded_assets_resolve_through_the_registry() {
        register();
        for uri in [
            TEXTURE_URI,
            FFON_URI,
            SITE_URI,
            "asset:tutorial/photo-1.jpg",
            "asset:tutorial/photo-6.jpg",
        ] {
            let bytes = sicompass_sdk::assets::resolve(uri)
                .unwrap_or_else(|| panic!("{uri} does not resolve"));
            assert!(!bytes.is_empty(), "{uri} resolved to nothing");
        }
    }

    #[test]
    fn the_uri_constants_match_the_keys_register_publishes_under() {
        // The URIs are literals so they can be `const`, which means a typo here
        // would not fail to compile — it would show up at runtime as an image that
        // silently does not draw.
        assert_eq!(
            TEXTURE_URI,
            sicompass_sdk::assets::uri("tutorial", "texture.jpg")
        );
        assert_eq!(
            FFON_URI,
            sicompass_sdk::assets::uri("tutorial", "ffon.json")
        );
    }

    #[test]
    fn every_asset_the_tutorial_emits_is_registered() {
        // The real guard: walk the whole tree, collect every `<image>`/`<link>`
        // value the provider actually produces, and require each `asset:` one to
        // resolve. A URI that no `register_bytes` call matches renders as nothing
        // at all, with no error anywhere.
        use sicompass_sdk::tags;
        register();

        fn walk(elems: &[FfonElement], out: &mut Vec<String>) {
            for e in elems {
                match e {
                    FfonElement::Str(s) => {
                        if let Some(v) = tags::extract_image(s) {
                            out.push(v);
                        }
                        if let Some(v) = tags::extract_link(s) {
                            out.push(v);
                        }
                    }
                    FfonElement::Obj(o) => {
                        if let Some(v) = tags::extract_image(&o.key) {
                            out.push(v);
                        }
                        if let Some(v) = tags::extract_link(&o.key) {
                            out.push(v);
                        }
                        walk(&o.children, out);
                    }
                }
            }
        }

        let mut found = Vec::new();
        walk(&nodes_to_ffon(SECTIONS, &PluginDirs::default()), &mut found);

        let assets: Vec<&String> = found
            .iter()
            .filter(|v| sicompass_sdk::assets::is_uri(v))
            .collect();
        assert!(
            assets.len() >= 2,
            "expected the tutorial to name at least an image and a link asset, found {found:?}"
        );
        for uri in assets {
            assert!(
                sicompass_sdk::assets::resolve(uri).is_some_and(|b| !b.is_empty()),
                "the tutorial emits {uri}, which nothing registered"
            );
        }
    }

    #[test]
    fn the_embedded_ffon_asset_is_still_parseable_ffon() {
        // `include_bytes!` proves the file exists; this proves it is still the thing
        // the `<link>` target expects to be able to open.
        let text = std::str::from_utf8(FFON_JSON).expect("ffon.json must be UTF-8");
        assert!(
            !sicompass_sdk::ffon::parse_json(text)
                .expect("ffon.json must parse as FFON JSON")
                .is_empty()
        );
    }

    #[test]
    fn the_embedded_texture_is_still_a_jpeg() {
        assert_eq!(
            &TEXTURE_JPG[..3],
            &[0xFF, 0xD8, 0xFF],
            "not a JPEG any more"
        );
    }

    fn joined(elems: &[FfonElement]) -> String {
        elems
            .iter()
            .filter_map(|e| e.as_str().map(|s| s.to_owned()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn section_keys(elems: &[FfonElement]) -> Vec<String> {
        elems
            .iter()
            .filter_map(|e| e.as_obj().map(|o| o.key.to_owned()))
            .collect()
    }

    /// The two buttons of the element mode example say which of them was pressed.
    #[test]
    fn test_each_of_the_two_buttons_says_which_one_was_pressed() {
        let mut p = provider();
        p.push_path("Interactive playground");
        p.on_button_press("first");
        let first = p.take_error().expect("the first button announces itself");
        p.on_button_press("second");
        let second = p.take_error().expect("the second button announces itself");
        assert_ne!(first, second);
        assert!(first.to_lowercase().contains("first"), "{first}");
        assert!(second.to_lowercase().contains("second"), "{second}");
    }

    #[test]
    fn test_demo_button_only_announces_and_changes_nothing() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let before = p.fetch();
        let path_before = p.current_path().to_owned();

        p.on_button_press("demo");

        // It confirms with a spoken line (drained once)...
        let msg = p
            .take_error()
            .expect("demo button must announce a confirmation");
        assert!(!msg.is_empty());
        assert!(p.take_error().is_none(), "announcement must be one-shot");
        // ...and otherwise leaves the path and rendered list untouched.
        assert_eq!(
            p.current_path(),
            path_before,
            "button press must not navigate"
        );
        assert_eq!(
            joined(&p.fetch()),
            joined(&before),
            "button press must not mutate the list"
        );
    }

    const SECTION_NAMES: [&str; 8] = [
        "Getting started",
        "Shortcuts at a glance",
        "Mouse and touch",
        "How it works",
        "The programs",
        "Interactive playground",
        "Settings and config",
        "Extending Sicompass",
    ];

    #[test]
    fn test_root_has_the_eight_sections_getting_started_first() {
        let mut p = provider();
        let elems = p.fetch();
        let keys = section_keys(&elems);
        assert_eq!(
            keys.len(),
            8,
            "expected exactly 8 top-level sections, got: {keys:?}"
        );
        assert!(
            keys[0].starts_with("Getting started"),
            "Getting started must be first, got: {:?}",
            keys[0]
        );
        for name in SECTION_NAMES {
            assert!(
                keys.iter().any(|k| k.starts_with(name)),
                "missing section {name}, got: {keys:?}"
            );
        }
    }

    #[test]
    fn test_getting_started_is_interactive() {
        let mut p = provider();
        // Enter via the rendered heading key.
        let gs_key = section_keys(&p.fetch())[0].clone();
        p.push_path(&gs_key);
        let elems = p.fetch();
        let text = joined(&elems);
        assert!(
            text.contains("<checkbox>"),
            "Getting started must contain a checkbox to toggle"
        );
        assert!(
            text.contains("<input>"),
            "Getting started must contain an input to edit"
        );
        assert!(
            section_keys(&elems)
                .iter()
                .any(|k| k.starts_with("Step inside")),
            "Getting started must contain a sub-branch to step into"
        );
    }

    #[test]
    fn test_shortcuts_has_the_five_mode_groups() {
        let mut p = provider();
        p.push_path("Shortcuts at a glance");
        let keys = section_keys(&p.fetch());
        for group in [
            "General mode",
            "Insert and edit mode",
            "Command and search",
            "Tabs and window",
            "Files, undo, and save",
        ] {
            assert!(
                keys.iter().any(|k| k == group),
                "missing shortcut group {group}, got: {keys:?}"
            );
        }
    }

    #[test]
    fn test_general_shortcuts_lead_with_the_key() {
        let mut p = provider();
        p.set_current_path("/Shortcuts at a glance/General mode");
        let elems = p.fetch();
        for line in elems.iter().filter_map(|e| e.as_str()) {
            assert!(
                line.contains(':'),
                "every shortcut line must lead with a key then ':', got: {line}"
            );
        }
        let text = joined(&elems);
        for token in ["Right", "Left", "Enter", "Escape", "Ctrl+W:", "m:", "b:"] {
            assert!(
                text.contains(token),
                "general shortcuts must mention {token}, got:\n{text}"
            );
        }
    }

    #[test]
    fn test_tabs_group_has_goto_mode_after_the_tab_switcher() {
        let mut p = provider();
        p.set_current_path("/Shortcuts at a glance/Tabs and window");
        let elems = p.fetch();
        let lines: Vec<&str> = elems.iter().filter_map(|e| e.as_str()).collect();
        let t = lines.iter().position(|s| s.starts_with("t:")).unwrap();
        assert!(lines[t + 1].starts_with("g:"), "{lines:?}");
    }

    #[test]
    fn test_tabs_group_lists_t_and_c_palettes_separately() {
        let mut p = provider();
        p.set_current_path("/Shortcuts at a glance/Tabs and window");
        let elems = p.fetch();
        // The tab switcher (t) and window controls (c) each get their own line.
        let has_t = elems
            .iter()
            .filter_map(|e| e.as_str())
            .any(|s| s.starts_with("t:"));
        let has_c = elems
            .iter()
            .filter_map(|e| e.as_str())
            .any(|s| s.starts_with("c:"));
        assert!(has_t, "tabs group must have a dedicated t: line");
        assert!(
            has_c,
            "tabs group must have a dedicated c: window-controls line"
        );
    }

    #[test]
    fn test_how_it_works_covers_the_model_and_undo_caveats() {
        let mut p = provider();
        p.push_path("How it works");
        let text = joined(&p.fetch()).to_lowercase();
        assert!(
            text.contains("hierarchy"),
            "must explain the hierarchy model"
        );
        assert!(text.contains("undo"), "must mention undo");
        assert!(
            text.contains("4 mib") || text.contains("redact"),
            "must mention an irreversibility caveat"
        );
    }

    /// Installs a fake plugin under `root`: its `plugin.json` and its
    /// `locales/en-US.ftl`. Each test uses its own plugin names, because the
    /// localizer the plugins' strings go into is one per process.
    fn install(root: &Path, name: &str, display_name: &str, en_us: &str) {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("locales")).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            format!(
                r#"{{"name":"{name}","displayName":"{display_name}","type":"process","entry":"plugin"}}"#
            ),
        )
        .unwrap();
        std::fs::write(dir.join("locales").join("en-US.ftl"), en_us).unwrap();
    }

    fn programs(root: &Path) -> Vec<String> {
        let mut p = TutorialProvider::with_plugins_dir(Some(root.to_owned()));
        p.push_path("The programs");
        p.fetch()
            .iter()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn test_programs_shows_each_plugins_own_tutorial_leaves_in_order() {
        let root = tempfile::tempdir().unwrap();
        install(
            root.path(),
            "tutfake-web",
            "fake web",
            "tutfake-web-description = Not shown, it has tutorial text\n\
             tutfake-web-tutorial = Fake web, from the Store: the first leaf\n\
             tutfake-web-tutorial-2 = b: the second leaf\n\
             tutfake-web-tutorial-3 = the third leaf\n",
        );
        let leaves = programs(root.path());
        let first = leaves
            .iter()
            .position(|l| l == "Fake web, from the Store: the first leaf")
            .unwrap_or_else(|| panic!("no first leaf in {leaves:?}"));
        assert_eq!(leaves[first + 1], "b: the second leaf");
        assert_eq!(leaves[first + 2], "the third leaf");
        assert!(
            !leaves.iter().any(|l| l.contains("Not shown")),
            "{leaves:?}"
        );
    }

    #[test]
    fn test_programs_falls_back_to_a_plugins_description() {
        let root = tempfile::tempdir().unwrap();
        install(
            root.path(),
            "tutfake-desc",
            "fake desc",
            "tutfake-desc-display-name = fake description\n\
             tutfake-desc-description = A list of things, from somewhere.\n",
        );
        let leaves = programs(root.path());
        assert!(
            leaves.contains(&"Fake description: A list of things, from somewhere.".to_owned()),
            "{leaves:?}"
        );
    }

    #[test]
    fn test_programs_leaves_out_a_plugin_with_no_text_or_unprefixed_ids() {
        let root = tempfile::tempdir().unwrap();
        install(
            root.path(),
            "tutfake-mute",
            "fake mute",
            "tutfake-mute-display-name = fake mute\n",
        );
        // The host refuses the whole file, so not even its own leaf resolves.
        install(
            root.path(),
            "tutfake-spoof",
            "fake spoof",
            "tutfake-spoof-tutorial = Spoofed leaf\ntutorial-prog-settings = Taken over\n",
        );
        let leaves = programs(root.path());
        assert!(
            !leaves
                .iter()
                .any(|l| l.contains("mute") || l.contains("Spoof")),
            "{leaves:?}"
        );
        assert!(
            !leaves.iter().any(|l| l == "Taken over"),
            "a plugin must not replace the tutorial's own text: {leaves:?}"
        );
    }

    #[test]
    fn test_programs_are_sorted_by_display_name_then_store_and_settings() {
        let root = tempfile::tempdir().unwrap();
        // Directory order is the opposite of display-name order.
        install(
            root.path(),
            "tutfake-a",
            "zebra",
            "tutfake-a-tutorial = Zebra leaf\n",
        );
        install(
            root.path(),
            "tutfake-b",
            "aardvark",
            "tutfake-b-tutorial = Aardvark leaf\n",
        );
        let leaves = programs(root.path());
        let at = |text: &str| {
            leaves
                .iter()
                .position(|l| l.starts_with(text))
                .unwrap_or_else(|| panic!("no {text} in {leaves:?}"))
        };
        assert!(at("Sicompass turns") < at("Aardvark leaf"));
        assert!(at("Aardvark leaf") < at("Zebra leaf"));
        assert!(at("Zebra leaf") < at("Store:"));
        assert!(at("Store:") < at("Settings:"));
    }

    #[test]
    fn test_programs_section_asks_to_be_read_again_after_an_install() {
        let root = tempfile::tempdir().unwrap();
        let mut p = TutorialProvider::with_plugins_dir(Some(root.path().to_owned()));
        // Built with the root's rows, then walked into without a fetch, the
        // way the renderer does it.
        p.fetch();
        p.push_path("The programs");
        assert!(!p.tick(), "nothing has changed yet");

        install(
            root.path(),
            "tutfake-late",
            "fake late",
            "tutfake-late-tutorial = Installed while the tutorial was open\n",
        );
        p.programs_checked = None; // past the once-a-second throttle
        assert!(p.tick(), "an install must have the section read again");
        assert!(
            joined(&p.fetch()).contains("Installed while the tutorial was open"),
            "the section read again must show the new plugin"
        );
        p.programs_checked = None;
        assert!(!p.tick(), "and once read, it is up to date");
    }

    #[test]
    fn test_only_the_programs_section_is_read_again() {
        let root = tempfile::tempdir().unwrap();
        let mut p = TutorialProvider::with_plugins_dir(Some(root.path().to_owned()));
        p.fetch();
        install(
            root.path(),
            "tutfake-elsewhere",
            "fake",
            "tutfake-elsewhere-tutorial = x\n",
        );
        // The root and the playground hold what the user ticked and typed.
        for path in ["/", "/Interactive playground"] {
            p.set_current_path(path);
            p.programs_checked = None;
            assert!(!p.tick(), "{path} must not be refreshed");
        }
    }

    #[test]
    fn test_a_plugin_the_configuration_provides_is_listed_once_with_its_own_text() {
        let system = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        install(
            system.path(),
            "tutfake-sys",
            "fake sys",
            "tutfake-sys-tutorial = Told by the configuration's copy\n",
        );
        install(
            user.path(),
            "tutfake-sys",
            "fake sys",
            "tutfake-sys-tutorial = Told by the user's copy\n",
        );
        let mut p = TutorialProvider::with_plugin_dirs(
            vec![system.path().to_owned()],
            Some(user.path().to_owned()),
        );
        p.push_path("The programs");
        let text = joined(&p.fetch());
        assert_eq!(text.matches("Told by").count(), 1, "got:\n{text}");
        assert!(
            text.contains("Told by the configuration's copy"),
            "got:\n{text}"
        );

        // A change in a system folder has the section read again too.
        p.programs_checked = None;
        assert!(!p.tick());
        install(
            system.path(),
            "tutfake-sys2",
            "fake sys2",
            "tutfake-sys2-tutorial = x\n",
        );
        p.programs_checked = None;
        assert!(p.tick());
    }

    #[test]
    fn test_programs_with_nothing_installed_points_to_the_store() {
        let root = tempfile::tempdir().unwrap();
        for dir in [Some(root.path().to_owned()), None] {
            let mut p = TutorialProvider::with_plugins_dir(dir);
            p.push_path("The programs");
            let text = joined(&p.fetch());
            assert!(text.contains("No programs installed yet"), "got:\n{text}");
            assert!(
                text.contains("Store:") && text.contains("Settings:"),
                "got:\n{text}"
            );
        }
    }

    /// The styled lists: a stylesheet, HTML-named tags, and a site brought in by link.
    #[test]
    fn test_style_section_has_a_stylesheet_and_markup() {
        let mut p = provider();
        assert!(p.markup(), "these rows are written as markup");
        p.push_path("Interactive playground");
        let section = section_keys(&p.fetch())
            .into_iter()
            .find(|k| k.starts_with("Styled lists"))
            .expect("a styled lists section");
        p.push_path(&section);
        let elems = p.fetch();
        let css = elems[0].as_str().expect("the first row");
        assert!(sicompass_sdk::markup::style_sheet(css).is_some(), "{css}");
        let keys = section_keys(&elems);
        assert!(
            keys.iter().any(|k| k.contains(r#"class="warm""#)),
            "{keys:?}"
        );
        assert!(
            keys.iter()
                .any(|k| k.contains("<link>asset:tutorial/site.json</link>")),
            "{keys:?}"
        );
    }

    /// The moving examples have a stylesheet with keyframes, and rows of markup that use them.
    #[test]
    fn test_the_motion_section_has_keyframes_and_rows_that_move() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let section = section_keys(&p.fetch())
            .into_iter()
            .find(|k| k.starts_with("Animation"))
            .expect("an animation section");
        p.push_path(&section);
        let elems = p.fetch();
        let css = elems[0].as_str().expect("the first row");
        let sheet = sicompass_sdk::markup::style_sheet(css).expect("a <style> row");
        for name in [
            "@keyframes wave",
            "@keyframes glow",
            "@keyframes spin",
            "transition",
        ] {
            assert!(sheet.contains(name), "{name} in {sheet}");
        }
        let rows: Vec<&str> = elems.iter().filter_map(|e| e.as_str()).collect();
        for class in ["dots", "glow", "square", "grow"] {
            assert!(
                rows.iter().any(|r| r.contains(&format!("class=\"{class}"))
                    && sicompass_sdk::markup::has_markup(r)),
                "{class}: {rows:?}"
            );
        }
        // The last row says how to hold it all still.
        assert!(
            rows.last()
                .is_some_and(|r| r.contains("prefers-reduced-motion")),
            "{rows:?}"
        );
    }

    /// The photo grid is one row with six pictures in it, each a stop in in element mode.
    #[test]
    fn test_the_photo_grid_is_one_row_of_six_pictures() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let section = section_keys(&p.fetch())
            .into_iter()
            .find(|k| k.starts_with("A grid of photos"))
            .expect("a photo grid section");
        p.push_path(&section);
        let elems = p.fetch();
        let rows: Vec<&str> = elems.iter().filter_map(|e| e.as_str()).collect();
        let grid = rows
            .iter()
            .find(|r| r.contains(r#"class="photos""#))
            .expect("the grid row");
        let counts = sicompass_sdk::markup::target_counts(grid);
        assert_eq!(counts.images, 6, "{grid}");
        for n in 1..=6 {
            assert!(
                sicompass_sdk::assets::resolve(&format!("asset:tutorial/photo-{n}.jpg")).is_some()
            );
        }
    }

    /// The marks at the start of a row are drawn as icons, so the tutorial says what they
    /// are and what the screen reader calls them.
    #[test]
    fn test_the_playground_explains_the_marks_and_what_is_said() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let elems = p.fetch();
        let marks = elems
            .iter()
            .filter_map(|e| e.as_str())
            .find(|r| r.contains("says ra,"))
            .expect("a row about the marks");
        for said in ["says ra,", "ra l", "does not say the dash", "says la."] {
            assert!(marks.contains(said), "{marks}");
        }
    }

    /// The video is one row with one video in it, from the tutorial's own assets.
    #[test]
    fn test_the_video_row_holds_one_video_from_an_asset() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let section = section_keys(&p.fetch())
            .into_iter()
            .find(|k| k.starts_with("Video"))
            .expect("a video section");
        p.push_path(&section);
        let elems = p.fetch();
        let row = elems
            .iter()
            .filter_map(|e| e.as_str())
            .find(|r| r.contains("<video"))
            .expect("the video row");
        let counts = sicompass_sdk::markup::target_counts(row);
        assert_eq!((counts.videos, counts.total()), (1, 1), "{row}");
        let target = &sicompass_sdk::markup::targets(row)[0];
        assert!(
            sicompass_sdk::assets::resolve(&target.value).is_some(),
            "{}",
            target.value
        );
    }

    /// The site is an FFON document, with a stylesheet of its own.
    #[test]
    fn test_the_small_site_is_ffon_with_a_stylesheet() {
        let elems =
            sicompass_sdk::ffon::parse_json(std::str::from_utf8(SITE_JSON).unwrap()).unwrap();
        let css = elems[0].as_str().expect("the first row");
        assert!(sicompass_sdk::markup::style_sheet(css).is_some(), "{css}");
    }

    /// In element mode needs rows that really hold several targets, each under a row
    /// saying which key to press. The instruction is a row of its own, because the
    /// text before a link is what the screen reader calls that link.
    #[test]
    fn test_in_element_section_has_rows_with_several_targets() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let section = section_keys(&p.fetch())
            .into_iter()
            .find(|k| k.starts_with("In element mode"))
            .expect("a in element mode section");
        p.push_path(&section);
        let rows: Vec<String> = p
            .fetch()
            .iter()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect();
        let counts: Vec<_> = rows
            .iter()
            .map(|r| sicompass_sdk::tags::target_counts(r))
            .collect();
        assert!(counts.iter().any(|c| c.links >= 3), "{rows:?}");
        assert!(counts.iter().any(|c| c.buttons >= 2), "{rows:?}");
        for pair in rows.windows(2) {
            if sicompass_sdk::tags::target_counts(&pair[1]).total() > 0 {
                assert!(
                    pair[0].starts_with("Press Right "),
                    "leads with the key: {}",
                    pair[0]
                );
                assert_eq!(sicompass_sdk::tags::target_counts(&pair[0]).total(), 0);
            }
        }
    }

    #[test]
    fn test_playground_has_every_element_type() {
        let mut p = provider();
        p.push_path("Interactive playground");
        let elems = p.fetch();
        let text = joined(&elems);
        assert!(
            text.contains("<checkbox checked>"),
            "must contain a checked checkbox"
        );
        assert!(text.contains("<button>"), "must contain a button");
        assert!(text.contains("<input>"), "must contain an input");
        assert!(text.contains("<image>"), "must contain an inline image");
        assert!(
            text.contains("Lorem ipsum"),
            "must contain the long passage for scroll practice"
        );
        assert!(
            text.contains(&format!("<input>{}</input>", lorem_ipsum())),
            "must contain the long passage as an input too"
        );
        // The link must be a navigable Obj (key carries <link>), not a Str leaf,
        // otherwise pressing Enter cannot lazy-load its contents.
        assert!(
            section_keys(&elems).iter().any(|k| k.contains("<link>")),
            "must contain a navigable link Obj"
        );
        assert!(
            section_keys(&elems)
                .iter()
                .any(|k| k.starts_with("<radio>")),
            "must contain a radio group"
        );
        // The image must carry text before and after it, so a screen reader
        // reads prefix, image, suffix rather than an unlabelled gap.
        let image_line = elems
            .iter()
            .filter_map(|e| e.as_str())
            .find(|s| s.contains("<image>"))
            .expect("an image leaf");
        let before = &image_line[..image_line.find("<image>").unwrap()];
        let after = &image_line[image_line.find("</image>").unwrap() + "</image>".len()..];
        assert!(
            !before.trim().is_empty(),
            "image must have prefix text, got: {image_line}"
        );
        assert!(
            !after.trim().is_empty(),
            "image must have suffix text, got: {image_line}"
        );
    }

    #[test]
    fn test_config_section_documents_logs() {
        let mut p = provider();
        p.push_path("Settings and config");
        let text = joined(&p.fetch());
        assert!(
            text.contains("sicompass.log"),
            "config section must document the log file"
        );
        assert!(
            text.contains("RUST_LOG"),
            "config section must mention RUST_LOG for stderr logging"
        );
        // All three platform log locations must be documented.
        assert!(
            text.contains(".local/state"),
            "must give the Linux log path"
        );
        assert!(
            text.contains("Library/Logs"),
            "must give the macOS log path"
        );
        assert!(
            text.contains("LOCALAPPDATA"),
            "must give the Windows log path"
        );
    }

    #[test]
    fn test_extending_points_to_docs_not_inline_abi() {
        let mut p = provider();
        p.push_path("Extending Sicompass");
        let text = joined(&p.fetch());
        assert!(
            // The reference program became a plugin in 0.2.0.
            text.contains("salesdemo-plugin-sicompass"),
            "must point to the reference program"
        );
        // Rust for built-ins, a program of its own for anything installed, one
        // that runs with the user's rights. The `native`, `script` and `wasm`
        // plugin kinds are gone, so naming them here would send a plugin
        // author down a road that no longer exists.
        assert!(
            text.contains("Rust") && text.contains("program of its own"),
            "must name Rust (the standard) and a program (the only installable kind)"
        );
        assert!(
            text.contains("with your rights"),
            "must say a plugin runs with the user's rights"
        );
        assert!(!text.contains("WASM"), "WASM plugins are gone");
        assert!(
            text.contains("docs/process-plugins.md"),
            "must point at the plugin contract rather than inlining it"
        );
    }

    // Path mechanics

    #[test]
    fn test_unknown_path_returns_empty() {
        let mut p = provider();
        p.push_path("NonExistentSection");
        assert!(p.fetch().is_empty());
    }

    #[test]
    fn test_nested_path_round_trips() {
        // A translated, display-stripped branch key must resolve back to its
        // children (the path the app records when you navigate in).
        let mut p = provider();
        p.set_current_path("/Shortcuts at a glance/General mode");
        let elems = p.fetch();
        assert!(!elems.is_empty());
        assert!(
            elems.iter().all(|e| e.is_str()),
            "General mode holds only shortcut leaves"
        );
    }

    #[test]
    fn test_pop_path_returns_to_root() {
        let mut p = provider();
        p.push_path("The programs");
        p.pop_path();
        assert_eq!(p.current_path(), "/");
        assert_eq!(section_keys(&p.fetch()).len(), 8);
    }

    // ---- The tutorial's rules (docs/tutorial-guidelines.md) ----------------

    const LOCALES: [(&str, &str); 4] = [
        ("en-US", include_str!("../locales/en-US.ftl")),
        ("nl-BE", include_str!("../locales/nl-BE.ftl")),
        ("fr-BE", include_str!("../locales/fr-BE.ftl")),
        ("de-BE", include_str!("../locales/de-BE.ftl")),
    ];

    /// The messages of a locale file as `(key, value)`, a value that runs on over
    /// indented lines joined with spaces. Comments and attributes are skipped. The
    /// same reading as sicompass-ui's `help_text::messages`, which holds the
    /// manual to the same rules.
    fn messages(ftl: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for line in ftl.lines() {
            if line.trim_start().starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                let more = line.trim();
                if !more.starts_with('.')
                    && let Some((_, value)) = out.last_mut()
                {
                    value.push(' ');
                    value.push_str(more);
                }
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty()
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    out.push((key.to_owned(), value.trim().to_owned()));
                }
            }
        }
        out
    }

    /// Every string exists in all four languages. A key missing from the active
    /// locale shows as its raw id, and one only another language has is never read.
    #[test]
    fn every_locale_has_the_same_tutorial_keys() {
        use std::collections::BTreeSet;
        let keys =
            |ftl: &str| -> BTreeSet<String> { messages(ftl).into_iter().map(|(k, _)| k).collect() };
        let english = keys(LOCALES[0].1);
        assert!(english.len() > 50, "parsed too few keys: {}", english.len());
        for (locale, ftl) in &LOCALES[1..] {
            let other = keys(ftl);
            let missing: Vec<_> = english.difference(&other).collect();
            let extra: Vec<_> = other.difference(&english).collect();
            assert!(missing.is_empty(), "{locale} is missing {missing:?}");
            assert!(
                extra.is_empty(),
                "{locale} has keys English lacks: {extra:?}"
            );
        }
    }

    /// The prose rule: no em dashes and no semicolons, in any language. A screen
    /// reader turns punctuation into pauses, and these two read oddly.
    #[test]
    fn tutorial_text_has_no_em_dash_or_semicolon() {
        let mut faults = Vec::new();
        for (locale, ftl) in LOCALES {
            for (key, value) in messages(ftl) {
                if value.contains('\u{2014}') {
                    faults.push(format!("{locale} {key}: an em dash"));
                }
                if value.contains(';') {
                    faults.push(format!("{locale} {key}: a semicolon"));
                }
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }
}
