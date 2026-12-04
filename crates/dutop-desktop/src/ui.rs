use crate::{controller::Controller, settings::Settings};
use dutop_core::{report::EntryKind, tree::Snapshot};
use eframe::egui::{self, Color32, RichText, Vec2};
use egui_phosphor::regular as icons;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

const BG: Color32 = Color32::from_rgb(18, 23, 30);
const SIDE: Color32 = Color32::from_rgb(14, 19, 25);
const TEXT: Color32 = Color32::from_rgb(231, 235, 240);
const MUTED: Color32 = Color32::from_rgb(151, 165, 179);
const LINE: Color32 = Color32::from_rgb(51, 62, 74);
const AMBER: Color32 = Color32::from_rgb(219, 157, 91);
const SELECTED: Color32 = Color32::from_rgb(38, 59, 79);

pub struct Desktop {
    controller: Controller,
    settings: Settings,
    settings_path: Option<PathBuf>,
    expanded: HashSet<usize>,
}

#[allow(clippy::collapsible_if)] // Keep OS-gated UI actions readable across targets.
impl Desktop {
    pub fn new(cc: &eframe::CreationContext<'_>, root: Option<PathBuf>) -> Self {
        configure_context(&cc.egui_ctx);
        let settings_path = Settings::location();
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let mut app = Self {
            controller: Controller::default(),
            settings,
            settings_path,
            expanded: HashSet::new(),
        };
        if let Some(root) = root {
            app.start(root);
        }
        app
    }

    fn start(&mut self, root: PathBuf) {
        if let Err(error) = self.controller.start(root) {
            self.controller.error = Some(error.to_string());
        }
    }
    fn save(&mut self) {
        if let Some(path) = &self.settings_path {
            if let Err(error) = self.settings.save(path) {
                self.controller.error = Some(format!("Could not save folder preferences: {error}"));
            }
        }
    }
    fn choose(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("Choose a root folder to analyze");
        if let Some(tree) = &self.controller.snapshot {
            dialog = dialog.set_directory(&tree.root);
        }
        if let Some(root) = dialog.pick_folder() {
            self.start(root);
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("saved-folders")
            .exact_width(224.0)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(20))
            .show(ctx, |ui| {
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::FOLDER).size(29.0).color(AMBER));
                    ui.label(RichText::new("dutop").size(28.0).strong());
                });
                ui.add_space(25.0);
                ui.label(
                    RichText::new("SAVED FOLDERS")
                        .size(13.0)
                        .color(MUTED)
                        .strong(),
                );
                let mut choose = None;
                let mut forget = None;
                let current = self.controller.snapshot.as_ref().map(|s| &s.root);
                for (i, root) in self.settings.roots.iter().enumerate() {
                    let selected = current == Some(root);
                    let title = format!("{}  {}", icons::FOLDER, basename(root));
                    let response = ui.add_enabled(
                        !self.controller.busy(),
                        egui::Button::new(RichText::new(title).size(17.0))
                            .selected(selected)
                            .truncate()
                            .min_size(Vec2::new(ui.available_width(), 40.0)),
                    );
                    if response.clicked() {
                        choose = Some(root.clone());
                    }
                    response
                        .on_hover_text(display_path(root))
                        .context_menu(|ui| {
                            if ui.button("Remove from saved folders").clicked() {
                                forget = Some(i);
                                ui.close_menu();
                            }
                        });
                }
                if let Some(index) = forget {
                    self.settings.roots.remove(index);
                    self.save();
                }
                if let Some(root) = choose {
                    self.start(root);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    if ui
                        .add_enabled(
                            !self.controller.busy(),
                            egui::Button::new(format!("{}  Add folder", icons::PLUS)),
                        )
                        .clicked()
                    {
                        self.choose();
                    }
                    ui.separator();
                    ui.label(
                        RichText::new("Local. Read-only. Yours.")
                            .size(12.0)
                            .color(MUTED),
                    );
                });
            });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::FOLDER_OPEN).size(24.0).color(MUTED));
            let path = self
                .controller
                .snapshot
                .as_ref()
                .map(|s| display_path(&s.root))
                .unwrap_or_else(|| "Choose a root folder".into());
            ui.add_sized(
                Vec2::new((ui.available_width() - 330.0).max(80.0), 36.0),
                egui::Label::new(path.clone()).truncate(),
            )
            .on_hover_text(path);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.controller.busy(),
                        egui::Button::new(RichText::new("Choose folder").color(BG)).fill(AMBER),
                    )
                    .clicked()
                {
                    self.choose();
                }
                if self.controller.busy() {
                    if ui.button(format!("{} Cancel", icons::X)).clicked() {
                        self.controller.cancel();
                    }
                } else if ui
                    .add_enabled(
                        self.controller.snapshot.is_some(),
                        egui::Button::new(format!("{} Rescan", icons::ARROW_CLOCKWISE)),
                    )
                    .clicked()
                {
                    if let Some(tree) = &self.controller.snapshot {
                        self.start(tree.root.clone());
                    }
                }
            });
        });
        ui.add_space(12.0);
        ui.separator();
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}

impl Desktop {
    fn render(&mut self, ctx: &egui::Context) {
        if self.controller.poll() {
            self.expanded.clear();
            if let Some(tree) = &self.controller.snapshot {
                self.settings.remember(tree.root.clone());
            }
            self.save();
        }
        if self.controller.busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        if !self.controller.busy() {
            let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
            if let Some(path) = dropped {
                self.start(path);
            }
        }
        self.sidebar(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(26))
            .show(ctx, |ui| {
                self.toolbar(ui);
                if let Some(error) = &self.controller.error {
                    ui.label(RichText::new(error).color(Color32::from_rgb(242, 145, 127)));
                }
                if let Some(tree) = &self.controller.snapshot {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(basename(&tree.root)).size(34.0).strong());
                            ui.label(RichText::new("Folder workspace").color(MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(human(tree.nodes[0].allocated))
                                        .size(34.0)
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(if tree.partial {
                                        "Partial allocated total"
                                    } else {
                                        "Total allocated"
                                    })
                                    .color(MUTED),
                                );
                            });
                        });
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Top");
                        changed = ui
                            .add(
                                egui::DragValue::new(&mut self.settings.top)
                                    .range(1..=99)
                                    .speed(0.2),
                            )
                            .changed();
                        ui.separator();
                        if self.controller.busy() {
                            ui.spinner();
                            ui.label(format!("Scanning · {} entries", self.controller.entries()));
                        } else {
                            ui.label(RichText::new(&self.controller.status).color(MUTED));
                        }
                    });
                    ui.add_space(18.0);
                    let footer_height = 42.0;
                    let height = (ui.available_height() - footer_height).max(180.0);
                    let width = ui.available_width();
                    ui.allocate_ui(Vec2::new(width, height), |ui| {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(width * 0.57, height),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.heading("Folders by size");
                                    ui.add_space(12.0);
                                    egui::ScrollArea::both()
                                        .id_salt("folder-tree")
                                        .max_width(width * 0.57)
                                        .auto_shrink([false, false])
                                        .max_height(height - 52.0)
                                        .show(ui, |ui| {
                                            folder_tree(
                                                ui,
                                                tree,
                                                &mut self.controller.selected,
                                                &mut self.expanded,
                                                self.settings.top,
                                            );
                                        });
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                Vec2::new((width * 0.43 - 24.0).max(200.0), height),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.heading("Largest files");
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(display_path(
                                                &tree.path(self.controller.selected),
                                            ))
                                            .small()
                                            .color(MUTED),
                                        )
                                        .truncate(),
                                    );
                                    egui::ScrollArea::vertical()
                                        .id_salt("details")
                                        .max_height(height - 52.0)
                                        .show(ui, |ui| {
                                            details(
                                                ui,
                                                tree,
                                                self.controller.selected,
                                                self.settings.top,
                                            );
                                        });
                                },
                            );
                        });
                    });
                    ui.separator();
                    let (folders, files) = tree.counts(0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("{folders} folders · {files} files/links"))
                                .strong(),
                        );
                        ui.label(
                            RichText::new("Full root total · Hidden entries included").color(MUTED),
                        );
                    });
                    if changed {
                        self.save();
                    }
                } else {
                    ui.add_space(90.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(icons::FOLDER_OPEN).size(64.0).color(AMBER));
                        ui.add_space(16.0);
                        ui.heading("Find what takes up space.");
                        ui.label(
                            RichText::new(
                                "Choose a folder or drop one here to explore its disk usage.",
                            )
                            .color(MUTED),
                        );
                        ui.add_space(12.0);
                        if self.controller.busy() {
                            ui.spinner();
                            ui.label(format!("Scanning · {} entries", self.controller.entries()));
                        } else if ui.button("Choose your first folder").clicked() {
                            self.choose();
                        }
                        if !self.controller.status.is_empty() {
                            ui.label(RichText::new(&self.controller.status).small().color(MUTED));
                        }
                    });
                }
            });
    }
}

fn folder_tree(
    ui: &mut egui::Ui,
    tree: &Snapshot,
    selected: &mut usize,
    expanded: &mut HashSet<usize>,
    top: usize,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("NAME").size(12.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("ALLOCATED / SHARE").size(12.0).color(MUTED));
        });
    });
    ui.separator();
    if ui
        .selectable_label(
            *selected == 0,
            format!("{}  {}", icons::HOUSE, basename(&tree.root)),
        )
        .clicked()
    {
        *selected = 0;
    }
    let mut rows: Vec<_> = tree
        .children(0, EntryKind::Folder, top)
        .into_iter()
        .rev()
        .map(|id| (id, 0_usize))
        .collect();
    while let Some((id, depth)) = rows.pop() {
        let node = &tree.nodes[id];
        let open = expanded.contains(&id);
        let has_children = tree.counts(id).0 > 0;
        let share = if tree.nodes[0].allocated == 0 {
            0.0
        } else {
            node.allocated as f32 / tree.nodes[0].allocated as f32
        };
        egui::Frame::new()
            .fill(if *selected == id { SELECTED } else { BG })
            .inner_margin(egui::Margin::symmetric(6, 7))
            .corner_radius(4)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let indent = (depth.min(12) * 16) as f32;
                    ui.add_space(indent.min((ui.available_width() - 330.0).max(0.0)));
                    let arrow = if open {
                        icons::CARET_DOWN
                    } else {
                        icons::CARET_RIGHT
                    };
                    if ui
                        .add_enabled(has_children, egui::Button::new(arrow).frame(false).small())
                        .clicked()
                    {
                        if open {
                            expanded.remove(&id);
                        } else {
                            expanded.insert(id);
                        }
                    }
                    ui.label(
                        RichText::new(icons::FOLDER)
                            .size(22.0)
                            .color(if *selected == id { AMBER } else { TEXT }),
                    );
                    let label = node.name.to_string_lossy();
                    if ui
                        .add_sized(
                            Vec2::new((ui.available_width() - 165.0).max(45.0), 25.0),
                            egui::Button::new(label.as_ref()).frame(false).truncate(),
                        )
                        .on_hover_text(display_path(&tree.path(id)))
                        .clicked()
                    {
                        *selected = id;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", share * 100.0))
                                .color(MUTED)
                                .size(14.0),
                        );
                        ui.label(RichText::new(human(node.allocated)).size(15.0));
                    });
                });
                let bar_width = (ui.available_width() - 48.0).max(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(38.0);
                    ui.add(
                        egui::ProgressBar::new(share)
                            .desired_width(bar_width)
                            .desired_height(5.0)
                            .fill(heat(share)),
                    );
                });
                if !node.complete {
                    ui.label(
                        RichText::new("Partial / inaccessible entries")
                            .small()
                            .color(AMBER),
                    );
                }
            });
        ui.separator();
        if expanded.contains(&id) {
            rows.extend(
                tree.children(id, EntryKind::Folder, top)
                    .into_iter()
                    .rev()
                    .map(|id| (id, depth + 1)),
            );
        }
    }
    let count = tree.counts(0).0;
    if count == 0 {
        ui.label(RichText::new("No subfolders in this root.").color(MUTED));
    } else if count > top {
        ui.label(
            RichText::new(format!(
                "Showing {top} of {count} root folders. Increase Top to see more."
            ))
            .small()
            .color(MUTED),
        );
    }
}

#[allow(clippy::collapsible_if)]
fn details(ui: &mut egui::Ui, tree: &Snapshot, selected: usize, top: usize) {
    let files = tree.children(selected, EntryKind::File, top);
    if files.is_empty() {
        ui.label(RichText::new("No immediate files in this folder.").color(MUTED));
    }
    for id in files {
        let node = &tree.nodes[id];
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if node.kind == EntryKind::Link {
                    icons::LINK
                } else {
                    icons::FILE
                })
                .size(22.0),
            );
            ui.add_sized(
                Vec2::new((ui.available_width() - 100.0).max(40.0), 28.0),
                egui::Label::new(node.name.to_string_lossy()).truncate(),
            )
            .on_hover_text(display_path(&tree.path(id)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(human(node.allocated));
            });
        });
        ui.separator();
    }
    ui.add_space(28.0);
    ui.separator();
    ui.add_space(14.0);
    let path = tree.path(selected);
    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::FOLDER).size(26.0).color(AMBER));
        ui.heading(basename(&path));
    });
    ui.label(RichText::new(display_path(&path)).small().color(MUTED));
    ui.label(
        RichText::new(human(tree.nodes[selected].allocated))
            .size(30.0)
            .color(AMBER)
            .strong(),
    );
    let (dirs, files) = tree.counts(selected);
    ui.label(RichText::new(format!("{dirs} folders · {files} files/links")).color(MUTED));
    if ui
        .link(format!("{}  Open in Explorer", icons::ARROW_SQUARE_OUT))
        .clicked()
    {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::{OsStrExt, OsStringExt};
            let units: Vec<_> = path.as_os_str().encode_wide().collect();
            let argument = std::ffi::OsString::from_wide(&crate::shell::explorer_units(&units));
            if let Err(error) = std::process::Command::new("explorer.exe")
                .arg(argument)
                .spawn()
            {
                rfd::MessageDialog::new()
                    .set_title("Could not open Explorer")
                    .set_description(error.to_string())
                    .show();
            }
        }
    }
    ui.add_space(16.0);
    ui.label(
        RichText::new("Reparse-point targets excluded. Rescan to refresh this observation.")
            .small()
            .color(MUTED),
    );
}

fn heat(share: f32) -> Color32 {
    if share >= 0.35 {
        Color32::from_rgb(231, 133, 113)
    } else if share >= 0.12 {
        Color32::from_rgb(232, 178, 91)
    } else {
        Color32::from_rgb(149, 179, 129)
    }
}
fn human(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        if n < 1024.0 || unit == "EiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.0;
    }
    unreachable!()
}
fn basename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn display_path(path: &Path) -> String {
    let value = path.to_string_lossy();
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        value.strip_prefix(r"\\?\").unwrap_or(&value).to_owned()
    }
}

#[allow(clippy::collapsible_if)]
fn configure_context(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(windows)]
    if let Some(windir) = std::env::var_os("WINDIR") {
        if let Ok(data) = std::fs::read(PathBuf::from(windir).join("Fonts/segoeui.ttf")) {
            fonts
                .font_data
                .insert("Segoe UI".into(), egui::FontData::from_owned(data).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Segoe UI".into());
        }
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    // Our custom panel fills are dark regardless of the OS theme. Select the
    // matching style before configuring it, including before the first OS event.
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = BG;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.selection.bg_fill = SELECTED;
    style.visuals.widgets.noninteractive.bg_stroke.color = LINE;
    style.spacing.item_spacing = Vec2::new(10.0, 12.0);
    style.spacing.button_padding = Vec2::new(14.0, 9.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(17.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(17.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(26.0));
    ctx.set_style(style);
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::collapsible_if)]
mod tests {
    use super::*;
    #[test]
    fn desktop_retains_readable_dark_style_when_system_theme_changes() {
        let ctx = egui::Context::default();
        configure_context(&ctx);
        // Native integrations deliver the OS theme after app creation and on changes.
        for system_theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            let _ = ctx.run(
                egui::RawInput {
                    system_theme: Some(system_theme),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(ui.visuals().text_color(), TEXT);
                        assert_eq!(ui.visuals().panel_fill, BG);
                        assert_eq!(ui.visuals().selection.bg_fill, SELECTED);
                        assert!(ui.visuals().dark_mode);
                        assert_eq!(ui.spacing().item_spacing, Vec2::new(10.0, 12.0));
                    });
                },
            );
        }
    }

    #[test]
    fn deep_tree_keeps_file_details_inside_the_smallest_window() {
        let root = tempfile::tempdir().unwrap();
        let mut path = root.path().to_path_buf();
        for _ in 0..14 {
            path.push("a-long-folder-name");
            std::fs::create_dir(&path).unwrap();
        }
        let snapshot =
            Snapshot::scan(root.path(), &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let expanded = (0..snapshot.nodes.len()).collect();
        let mut controller = Controller::default();
        controller.snapshot = Some(snapshot);
        let mut app = Desktop {
            controller,
            settings: Settings::default(),
            settings_path: None,
            expanded,
        };
        let ctx = egui::Context::default();
        configure_context(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(920.0, 620.0));
        let mut shapes = vec![];
        for _ in 0..3 {
            shapes = ctx
                .run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| app.render(ctx),
                )
                .shapes;
        }
        let title = shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    if text.galley.text() == "Largest files" {
                        return Some((text, shape.clip_rect));
                    }
                }
                None
            })
            .expect("file details title must remain rendered");
        let bounds = egui::Rect::from_min_size(title.0.pos, title.0.galley.size());
        assert!(
            bounds.right() <= screen.right() - 20.0,
            "details escaped the window: {bounds:?}"
        );
        assert!(
            bounds.left() < 660.0,
            "tree pushed details beyond its column: {bounds:?}"
        );
        assert!(title.1.intersects(bounds), "details are clipped away");
    }
}
