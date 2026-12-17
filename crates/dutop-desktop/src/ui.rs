use crate::{controller::Controller, settings::Settings};
use dutop_core::{report::EntryKind, tree::Snapshot};
use eframe::egui::{self, Color32, RichText, Vec2};
use egui_phosphor::regular as icons;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

const BG: Color32 = Color32::from_rgb(248, 250, 252);
const SURFACE: Color32 = Color32::WHITE;
const SIDE: Color32 = Color32::from_rgb(239, 243, 247);
const TEXT: Color32 = Color32::from_rgb(32, 43, 58);
const MUTED: Color32 = Color32::from_rgb(91, 107, 125);
const LINE: Color32 = Color32::from_rgb(219, 226, 234);
const AMBER: Color32 = Color32::from_rgb(164, 91, 17);
const ACCENT: Color32 = Color32::from_rgb(41, 100, 174);
const SELECTED: Color32 = Color32::from_rgb(226, 237, 251);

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

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("saved-folders")
            .exact_size(204.0)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(16))
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::FOLDER).size(25.0).color(AMBER));
                    ui.label(RichText::new("dutop").size(24.0).strong());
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
                        egui::Button::new(RichText::new(title).size(14.0))
                            .frame(selected)
                            .fill(if selected { SELECTED } else { SIDE })
                            .selected(selected)
                            .truncate()
                            .min_size(Vec2::new(ui.available_width(), 36.0)),
                    );
                    if response.clicked() {
                        choose = Some(root.clone());
                    }
                    response
                        .on_hover_text(display_path(root))
                        .context_menu(|ui| {
                            if ui.button("Remove from saved folders").clicked() {
                                forget = Some(i);
                                ui.close();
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
                            egui::Button::new(format!("{}  Add folder", icons::PLUS))
                                .min_size(Vec2::new(ui.available_width(), 34.0)),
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
                Vec2::new((ui.available_width() - 248.0).max(70.0), 32.0),
                egui::Label::new(RichText::new(path.clone()).color(MUTED)).truncate(),
            )
            .on_hover_text(path);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.controller.busy(),
                        egui::Button::new(RichText::new("Choose folder").color(SURFACE))
                            .fill(ACCENT),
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
        ui.add_space(10.0);
        ui.separator();
    }
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.render(ui);
    }
}

impl Desktop {
    fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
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
            let dropped =
                ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
            if let Some(path) = dropped {
                self.start(path);
            }
        }
        self.sidebar(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(22))
            .show(ui, |ui| {
                self.toolbar(ui);
                if let Some(error) = &self.controller.error {
                    ui.label(RichText::new(error).color(Color32::from_rgb(242, 145, 127)));
                }
                if let Some(tree) = &self.controller.snapshot {
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let total_width = 180.0;
                        let title_width = (ui.available_width() - total_width - 12.0).max(100.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(title_width, 66.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_min_width(title_width);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(basename(&tree.root)).size(28.0).strong(),
                                    )
                                    .truncate(),
                                );
                                ui.label(RichText::new("Folder overview").color(MUTED));
                            },
                        );
                        ui.allocate_ui_with_layout(
                            Vec2::new(total_width, 66.0),
                            egui::Layout::top_down(egui::Align::Max),
                            |ui| {
                                ui.set_min_width(total_width);
                                ui.label(
                                    RichText::new(human(tree.nodes[0].allocated))
                                        .size(28.0)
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
                            },
                        );
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Show top").color(MUTED));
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
                    ui.add_space(14.0);
                    let footer_height = 42.0;
                    let height = (ui.available_height() - footer_height).max(180.0);
                    let width = ui.available_width();
                    ui.allocate_ui(Vec2::new(width, height), |ui| {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(width * 0.60 - 6.0, height),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.heading("Folders by size");
                                    ui.add_space(8.0);
                                    egui::ScrollArea::both()
                                        .id_salt("folder-tree")
                                        .max_width(width * 0.60 - 6.0)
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
                                Vec2::new((width * 0.40 - 20.0).max(200.0), height),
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
                                        .max_height(height - 68.0)
                                        .show(ui, |ui| {
                                            details(
                                                ui,
                                                tree,
                                                self.controller.selected,
                                                self.settings.top,
                                                (height * 0.5).max(100.0),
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

fn table_cell(
    ui: &mut egui::Ui,
    width: f32,
    text: RichText,
    align: egui::Align,
    sense: egui::Sense,
) -> egui::Response {
    let layout = if align == egui::Align::Max {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    ui.allocate_ui_with_layout(Vec2::new(width.max(1.0), 28.0), layout, |ui| {
        ui.set_min_width(width.max(1.0));
        ui.add(egui::Label::new(text).truncate().sense(sense))
    })
    .inner
}

fn folder_tree(
    ui: &mut egui::Ui,
    tree: &Snapshot,
    selected: &mut usize,
    expanded: &mut HashSet<usize>,
    top: usize,
) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let row_width = ui.available_width();
    let bar_width = if ui.available_width() >= 520.0 {
        88.0
    } else {
        0.0
    };
    let metrics_width = 80.0
        + 52.0
        + 16.0
        + if bar_width > 0.0 {
            bar_width + 8.0
        } else {
            0.0
        };
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let name_width = (ui.available_width() - metrics_width - 14.0).max(65.0);
        table_cell(
            ui,
            name_width,
            RichText::new("NAME").size(11.0).color(MUTED),
            egui::Align::Min,
            egui::Sense::hover(),
        );
        table_cell(
            ui,
            80.0,
            RichText::new("ALLOCATED").size(11.0).color(MUTED),
            egui::Align::Max,
            egui::Sense::hover(),
        );
        table_cell(
            ui,
            52.0,
            RichText::new("SHARE").size(11.0).color(MUTED),
            egui::Align::Max,
            egui::Sense::hover(),
        );
        if bar_width > 0.0 {
            table_cell(
                ui,
                bar_width,
                RichText::new("OF ROOT").size(11.0).color(MUTED),
                egui::Align::Min,
                egui::Sense::hover(),
            );
        }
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
    ui.add_space(5.0);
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
            .fill(if *selected == id { SELECTED } else { SURFACE })
            .inner_margin(egui::Margin::symmetric(6, 4))
            .corner_radius(5)
            .show(ui, |ui| {
                ui.set_width((row_width - 12.0).max(1.0));
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - metrics_width - 8.0).max(85.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(name_width, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(name_width);
                            let indent = (depth.min(12) * 14) as f32;
                            ui.add_space(indent.min((name_width - 130.0).max(0.0)));
                            let arrow = if open {
                                icons::CARET_DOWN
                            } else {
                                icons::CARET_RIGHT
                            };
                            if ui
                                .add_enabled(
                                    has_children,
                                    egui::Button::new(arrow).frame(false).small(),
                                )
                                .clicked()
                            {
                                if open {
                                    expanded.remove(&id);
                                } else {
                                    expanded.insert(id);
                                }
                            }
                            ui.label(RichText::new(icons::FOLDER).size(19.0).color(AMBER));
                            if table_cell(
                                ui,
                                ui.available_width(),
                                RichText::new(node.name.to_string_lossy()).color(TEXT),
                                egui::Align::Min,
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(display_path(&tree.path(id)))
                            .clicked()
                            {
                                *selected = id;
                            }
                        },
                    );
                    table_cell(
                        ui,
                        80.0,
                        RichText::new(human(node.allocated)).strong(),
                        egui::Align::Max,
                        egui::Sense::hover(),
                    );
                    table_cell(
                        ui,
                        52.0,
                        RichText::new(format!("{:.1}%", share * 100.0)).color(MUTED),
                        egui::Align::Max,
                        egui::Sense::hover(),
                    );
                    if bar_width > 0.0 {
                        ui.scope(|ui| {
                            ui.visuals_mut().extreme_bg_color = LINE;
                            ui.add(
                                egui::ProgressBar::new(share)
                                    .desired_width(bar_width)
                                    .desired_height(7.0)
                                    .fill(heat(share)),
                            );
                        });
                    }
                });
                if !node.complete {
                    ui.label(
                        RichText::new("Partial / inaccessible entries")
                            .small()
                            .color(AMBER),
                    );
                }
            });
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
        ui.add_space(8.0);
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
fn details(ui: &mut egui::Ui, tree: &Snapshot, selected: usize, top: usize, files_height: f32) {
    let files = tree.children(selected, EntryKind::File, top);
    egui::ScrollArea::vertical()
        .id_salt("largest-files")
        .max_height(files_height)
        .show(ui, |ui| {
            if files.is_empty() {
                ui.label(RichText::new("No immediate files in this folder.").color(MUTED));
            }
            for id in files {
                let node = &tree.nodes[id];
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if node.kind == EntryKind::Link {
                            icons::LINK
                        } else {
                            icons::FILE
                        })
                        .size(22.0),
                    );
                    table_cell(
                        ui,
                        (ui.available_width() - 90.0).max(40.0),
                        RichText::new(node.name.to_string_lossy()),
                        egui::Align::Min,
                        egui::Sense::hover(),
                    )
                    .on_hover_text(display_path(&tree.path(id)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(human(node.allocated));
                    });
                });
                ui.separator();
            }
        });
    ui.add_space(18.0);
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
    // Use a complete light style even when the OS sends a dark-theme event.
    ctx.set_theme(egui::Theme::Light);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = BG;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.selection.bg_fill = SELECTED;
    style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT);
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.faint_bg_color = SIDE;
    style.visuals.extreme_bg_color = SURFACE;
    style.visuals.widgets.inactive.bg_fill = SURFACE;
    style.visuals.widgets.inactive.weak_bg_fill = SURFACE;
    style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, LINE);
    style.visuals.widgets.hovered.bg_fill = SELECTED;
    style.visuals.widgets.hovered.weak_bg_fill = SELECTED;
    style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    style.visuals.widgets.active.bg_fill = SELECTED;
    style.visuals.widgets.active.weak_bg_fill = SELECTED;
    style.visuals.widgets.noninteractive.bg_stroke.color = LINE;
    style.visuals.widgets.noninteractive.bg_fill = LINE;
    style.visuals.widgets.noninteractive.weak_bg_fill = LINE;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(19.0));
    ctx.set_style_of(egui::Theme::Light, style);
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::collapsible_if)]
mod tests {
    use super::*;
    #[test]
    fn desktop_retains_readable_light_style_when_system_theme_changes() {
        let ctx = egui::Context::default();
        configure_context(&ctx);
        // Native integrations deliver the OS theme after app creation and on changes.
        for system_theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    system_theme: Some(system_theme),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        assert_eq!(ui.visuals().text_color(), TEXT);
                        assert_eq!(ui.visuals().panel_fill, BG);
                        assert_eq!(ui.visuals().selection.bg_fill, SELECTED);
                        assert!(!ui.visuals().dark_mode);
                    });
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn folder_rows_are_compact_with_left_aligned_names() {
        let root = tempfile::tempdir().unwrap();
        for name in ["first-folder", "second-folder"] {
            std::fs::create_dir(root.path().join(name)).unwrap();
        }
        let snapshot =
            Snapshot::scan(root.path(), &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let ctx = egui::Context::default();
        configure_context(&ctx);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(700.0, 500.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    folder_tree(ui, &snapshot, &mut 0, &mut HashSet::new(), 10);
                });
            },
        );
        output.textures_delta.clear();
        let position = |name| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.text() == name {
                            return Some(text.pos);
                        }
                    }
                    None
                })
                .expect("folder label is rendered")
        };
        let first = position("first-folder");
        let second = position("second-folder");
        assert!(first.x < 110.0, "folder name is centered: {first:?}");
        assert!(second.y - first.y <= 48.0, "folder rows are too tall");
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
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| app.render(ui),
            );
            output.textures_delta.clear();
            shapes = output.shapes;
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
