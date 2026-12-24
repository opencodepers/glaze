//! Design panel tabs for v3.3.0: recipe browser, variant compare, prompt queue
//! and save-to-library actions. The Generate tab stays in `app.rs`.

use super::*;

impl GlazeApp {
    pub(super) fn design_recipes_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        if !self.design.recipe_loaded {
            self.refresh_design_recipes();
        }
        let mut refresh = false;
        let mut use_prompt: Option<String> = None;
        let mut select_recipe: Option<usize> = None;
        ui.horizontal(|ui| {
            primer::caption(ui, "SEARCH");
            primer::text_edit(
                ui,
                &mut self.design.recipe_search,
                "Filter by name, id, summary or material keyword",
                (ui.available_width() - 110.0).max(200.0),
            );
            if primer::small_button_icon(ui, "Refresh", "sync-16")
                .on_hover_text("Reload built-in and user-supplied recipes from the recipes folder")
                .clicked()
            {
                refresh = true;
            }
        });
        ui.add_space(2.0);
        let builtin = self
            .design
            .recipe_rows
            .iter()
            .filter(|r| !r.user_supplied)
            .count();
        let custom = self
            .design
            .recipe_rows
            .iter()
            .filter(|r| r.user_supplied)
            .count();
        ui.horizontal_wrapped(|ui| {
            primer::badge(
                ui,
                &format!("{builtin} built-in"),
                p.fg_muted,
                p.bg_neutral_muted,
            );
            primer::badge(
                ui,
                &format!("{custom} user-supplied"),
                p.fg_accent,
                p.bg_accent_muted,
            );
            primer::caption(
                ui,
                "User-supplied recipes come from the recipes folder and rank with the built-ins.",
            );
        });
        if let Some(err) = &self.design.recipe_error {
            primer::notice(ui, primer::NoticeKind::Danger, err);
        }
        if !self.design.recipe_skipped.is_empty() {
            ui.add_space(2.0);
            let msg = format!(
                "Skipped recipe files ({}): {}",
                self.design.recipe_skipped.len(),
                self.design.recipe_skipped.join("; ")
            );
            primer::notice(ui, primer::NoticeKind::Warning, &msg);
        }
        let query = self.design.recipe_search.trim().to_ascii_lowercase();
        let mut visible: Vec<usize> = self
            .design
            .recipe_rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                query.is_empty()
                    || r.id.to_ascii_lowercase().contains(&query)
                    || r.name.to_ascii_lowercase().contains(&query)
                    || r.summary.to_ascii_lowercase().contains(&query)
                    || r.materials.to_ascii_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        // User-supplied recipes come first so their badge is visible without scrolling.
        visible.sort_by_key(|&i| !self.design.recipe_rows[i].user_supplied);
        ui.add_space(4.0);
        if self.design.recipe_rows.is_empty() {
            primer::card(ui)
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    primer::subheading(ui, "No recipes loaded");
                    primer::muted(
                        ui,
                        "No built-in or user-supplied recipe files are available. Add a glaze-recipe v1 JSON file to the recipes folder and choose Refresh.",
                    );
                });
        } else if visible.is_empty() {
            primer::card(ui)
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    primer::subheading(ui, "No recipe matches this search");
                    primer::muted(
                        ui,
                        "Clear the search box or try a material keyword such as iron, moss or terracotta.",
                    );
                });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("design-recipes-list")
                .max_height(96.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for idx in visible {
                        let r = &self.design.recipe_rows[idx];
                        let is_selected = idx == self.design.recipe_selected;
                        egui::Frame::none()
                            .fill(if is_selected { p.bg_accent_muted } else { p.bg_default })
                            .stroke(egui::Stroke::new(
                                if is_selected { 2.0_f32 } else { 1.0_f32 },
                                if is_selected { p.border_accent_emphasis } else { p.border_default },
                            ))
                            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                            .inner_margin(egui::Margin::same(8.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&r.name)
                                            .font(primer::semibold_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(ui, &r.id, p.fg_muted, p.bg_neutral_muted);
                                    if is_selected {
                                        primer::badge(ui, "selected", p.fg_accent, p.bg_accent_muted);
                                    }
                                    if r.user_supplied {
                                        primer::badge(
                                            ui,
                                            "user-supplied",
                                            p.fg_accent,
                                            p.bg_accent_muted,
                                        );
                                    } else {
                                        primer::badge(
                                            ui,
                                            &r.source,
                                            p.fg_muted,
                                            p.bg_neutral_muted,
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if primer::small_button_enabled(
                                                ui,
                                                !r.example.is_empty(),
                                                "Use prompt",
                                                Some("play-16"),
                                            )
                                            .on_hover_text(
                                                "Put the example prompt in Generate and build this recipe",
                                            )
                                            .clicked()
                                            {
                                                use_prompt = Some(r.example.clone());
                                            }
                                            if primer::small_button_enabled(
                                                ui,
                                                !is_selected,
                                                "Select",
                                                Some("check-16"),
                                            )
                                            .on_hover_text("Select this recipe for the Variations section below")
                                            .clicked()
                                            {
                                                select_recipe = Some(idx);
                                            }
                                        },
                                    );
                                });
                                primer::caption(ui, &r.summary);
                                primer::caption(ui, format!("Material keywords: {}", r.materials));
                                primer::caption(ui, format!("Example: {}", r.example));
                            });
                        ui.add_space(4.0);
                    }
                });
        }
        if let Some(idx) = select_recipe {
            self.design.recipe_selected = idx;
        }
        if refresh {
            self.refresh_design_recipes();
        }
        self.design_variations_ui(ui, ctx);
        if let Some(prompt) = use_prompt {
            self.design.prompt = prompt;
            self.design.tab = DesignTab::Generate;
            self.start_design(ctx);
        }
    }

    /// Variations section inside the Recipes tab (v3.5.0): count and seed controls,
    /// Run button, a compare grid of up to four 512 px previews and save to library.
    fn design_variations_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        ui.add_space(4.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        let recipe_name = self
            .design
            .recipe_rows
            .get(self.design.recipe_selected)
            .map(|r| format!("{} ({})", r.name, r.id))
            .unwrap_or_else(|| "no recipe selected".to_string());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.label(
                RichText::new("Variations")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, &recipe_name, p.fg_accent, p.bg_accent_muted);
            primer::badge(
                ui,
                &format!("{} deterministic", self.design.variation_count),
                p.fg_muted,
                p.bg_neutral_muted,
            );
        });
        primer::caption(
            ui,
            "Generate N deterministic variations of the selected recipe. Only parameters declared in the recipe\'s variations block are perturbed; the same seed and count give byte-identical output.",
        );
        ui.add_space(3.0);
        let mut run_clicked = false;
        let mut save_clicked = false;
        let working = self.design.variation_state == DesignVariationState::Working;
        ui.horizontal(|ui| {
            primer::caption(ui, "COUNT");
            ui.add_enabled_ui(!working, |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.design.variation_count)
                        .range(1..=8)
                        .speed(1),
                )
                .on_hover_text("Number of variations (1..=8; the grid shows up to four 512 px previews)");
            });
            primer::caption(ui, "SEED");
            ui.add_enabled_ui(!working, |ui| {
                let resp = primer::text_edit(
                    ui,
                    &mut self.design.variation_seed_text,
                    "base seed",
                    120.0,
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run_clicked = true;
                }
            });
            ui.add_space(8.0);
            if self.design.variation_state == DesignVariationState::Done
                && primer::primary_button_enabled(ui, true, "Save variation to library", Some("star-16"))
                    .on_hover_text("Write the selected variation project and a star rating into the material library")
                    .clicked()
            {
                save_clicked = true;
            }
            if primer::primary_button_enabled(ui, !working && self.design.variation_rx.is_none(), "Run", Some("play-16"))
                .on_hover_text("Generate variations, write their projects and render up to four 512 px previews")
                .clicked()
            {
                run_clicked = true;
            }
            if working {
                primer::badge(ui, "working", p.fg_accent, p.bg_accent_muted);
            }
        });
        ui.add_space(4.0);
        match self.design.variation_state {
            DesignVariationState::Empty => {
                primer::card(ui)
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "No variations yet");
                        primer::muted(
                            ui,
                            "Choose a recipe above, set the count and seed, then Run. Each variation gets its own folder with a .glaze project and a deterministic seed.",
                        );
                    });
            }
            DesignVariationState::Working => {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    &format!(
                        "Generating {} variation(s) of \"{}\" with seed {} and rendering up to four 512 px previews on CPU...",
                        self.design.variation_count,
                        self.design.recipe_rows.get(self.design.recipe_selected).map(|r| r.name.as_str()).unwrap_or("recipe"),
                        self.design.variation_seed_text
                    ),
                );
                ui.add_space(4.0);
                primer::progress_bar(ui, 0.5, ui.available_width().min(520.0));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    for i in 0..self.design.variation_count.min(4) {
                        egui::Frame::none()
                            .fill(p.bg_default)
                            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                            .inner_margin(egui::Margin::same(6.0))
                            .show(ui, |ui| {
                                ui.set_width(152.0);
                                ui.vertical(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(136.0, 136.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, primer::RADIUS_MEDIUM, p.bg_neutral_muted);
                                    primer::caption(ui, format!("Variation {:02}", i + 1));
                                    primer::caption(ui, "rendering 512 px preview...");
                                });
                            });
                    }
                });
            }
            DesignVariationState::Error => {
                if let Some(err) = &self.design.variation_error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                ui.add_space(4.0);
                primer::card(ui)
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "Variations did not run");
                        primer::muted(
                            ui,
                            "Fix the seed, count or recipe and choose Run again. Existing variation folders are left untouched on error.",
                        );
                    });
            }
            DesignVariationState::Done => {
                if let Some(note) = &self.design.variation_note {
                    primer::notice(ui, primer::NoticeKind::Success, note);
                }
                if let Some(err) = &self.design.variation_error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                ui.add_space(5.0);
                let entries = self
                    .design
                    .variation_report
                    .as_ref()
                    .map(|r| r.entries.clone())
                    .unwrap_or_default();
                let mut select: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    for (i, entry) in entries.iter().take(4).enumerate() {
                        let selected = i == self.design.variation_selected;
                        let hash_short: String = entry.sha256.chars().take(12).collect();
                        let changed: String = if entry.changed_parameters.is_empty() {
                            "no changes".to_string()
                        } else {
                            entry
                                .changed_parameters
                                .iter()
                                .map(|c| c.name.clone())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        egui::Frame::none()
                            .fill(if selected { p.bg_accent_muted } else { p.bg_default })
                            .stroke(egui::Stroke::new(
                                if selected { 2.0_f32 } else { 1.0_f32 },
                                if selected { p.border_accent_emphasis } else { p.border_default },
                            ))
                            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                            .inner_margin(egui::Margin::same(6.0))
                            .show(ui, |ui| {
                                ui.set_width(152.0);
                                ui.vertical(|ui| {
                                    let tex = self.design.variation_thumbs.get(i).and_then(|t| t.clone());
                                    if let Some(tex) = tex {
                                        if ui
                                            .add(
                                                egui::ImageButton::new(egui::Image::new((
                                                    tex.id(),
                                                    egui::vec2(136.0, 136.0),
                                                )))
                                                .frame(false),
                                            )
                                            .on_hover_text("Select this variation")
                                            .clicked()
                                        {
                                            select = Some(i);
                                        }
                                    } else {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(136.0, 136.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(rect, primer::RADIUS_MEDIUM, p.bg_neutral_muted);
                                        primer::caption(ui, "preview unavailable");
                                    }
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        primer::caption(ui, format!("Variation {:02}", entry.variation));
                                        if selected {
                                            primer::badge(ui, "selected", p.fg_success, p.bg_success_muted);
                                        }
                                    });
                                    primer::caption(ui, format!("seed {} · changed: {changed}", entry.seed));
                                    primer::caption(ui, format!("sha256 {hash_short}..."));
                                });
                            });
                    }
                });
                if let Some(i) = select {
                    self.design.variation_selected = i;
                }
                if entries.is_empty() {
                    primer::muted(ui, "No variation entries were written.");
                } else {
                    ui.add_space(4.0);
                    primer::caption(
                        ui,
                        format!(
                            "Grid shows {} of {} variation(s) at 512 px lit. Selected: Variation {:02}.",
                            entries.len().min(4),
                            entries.len(),
                            self.design.variation_selected + 1
                        ),
                    );
                    if let Some(note) = &self.design.variation_save_note {
                        ui.add_space(3.0);
                        primer::notice(ui, primer::NoticeKind::Success, note);
                    }
                    if let Some(err) = &self.design.variation_save_error {
                        ui.add_space(3.0);
                        primer::notice(ui, primer::NoticeKind::Danger, err);
                    }
                }
            }
        }
        if run_clicked {
            self.start_recipe_variations(ctx);
        }
        if save_clicked {
            self.save_recipe_variation();
        }
    }

    pub(super) fn design_compare_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut go_generate = false;
        let mut save_now = false;
        let mut select_and_save: Option<usize> = None;
        match self.design.status {
            DesignUiStatus::Empty | DesignUiStatus::Error => {
                if let Some(err) = &self.design.error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                primer::card(ui)
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "Compare variants");
                        primer::muted(
                            ui,
                            "Generate variants first. The compare view shows up to three variants side by side as 1024 px lit previews rendered on CPU.",
                        );
                    });
                ui.add_space(6.0);
                if primer::small_button_icon(ui, "Go to Generate", "paintbrush-16").clicked() {
                    go_generate = true;
                }
            }
            DesignUiStatus::Loading => {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    "Building variants before rendering the compare previews...",
                );
                ui.add_space(4.0);
                primer::progress_bar(ui, 0.5, ui.available_width().min(480.0));
            }
            DesignUiStatus::Done => {
                if self.design.compare_rx.is_none()
                    && !self.design.compare_running
                    && self.design.compare_error.is_none()
                    && (self.design.compare_for != self.design.generation
                        || self.design.compare_thumbs.iter().all(|t| t.is_none()))
                {
                    self.start_design_compare(ctx);
                }
                if let Some(result) = self.design.result.as_ref() {
                    let parsed = &result.parsed;
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(ui, &parsed.recipe_name, p.fg_accent, p.bg_accent_muted);
                        if let Some(blend) = &parsed.blend {
                            primer::badge(
                                ui,
                                &format!("blend + {}", blend.layer_recipe_name),
                                p.fg_success,
                                p.bg_success_muted,
                            );
                        }
                        if !parsed.matched || parsed.blend_note.is_some() {
                            primer::badge(
                                ui,
                                "fallback",
                                p.fg_attention,
                                p.bg_attention_muted,
                            );
                        }
                        primer::badge(
                            ui,
                            "up to 3 variants at 1024 px lit",
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                    });
                    if let Some(fallback) = &parsed.fallback {
                        ui.add_space(2.0);
                        primer::notice(ui, primer::NoticeKind::Warning, fallback);
                    }
                    if let Some(note) = &parsed.blend_note {
                        ui.add_space(2.0);
                        primer::notice(ui, primer::NoticeKind::Warning, note);
                    }
                }
                if let Some(err) = &self.design.compare_error {
                    ui.add_space(2.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                ui.add_space(6.0);
                let count = self.design.compare_thumbs.len().min(3);
                if self.design.compare_running
                    && self.design.compare_thumbs.iter().all(|t| t.is_none())
                {
                    primer::notice(
                        ui,
                        primer::NoticeKind::Info,
                        "Rendering 1024 px lit previews for the first three variants on CPU...",
                    );
                    ui.add_space(4.0);
                    primer::progress_bar(ui, 0.5, ui.available_width().min(480.0));
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for i in 0..count {
                        let selected = self.design.selected == i;
                        let variant_meta = self
                            .design
                            .result
                            .as_ref()
                            .and_then(|r| r.variants.get(i))
                            .map(|v| {
                                format!(
                                    "{} - seed {} - wear {:.0}% - {} nodes",
                                    v.noise_family,
                                    v.seed,
                                    v.wear * 100.0,
                                    v.project.nodes.len()
                                )
                            })
                            .unwrap_or_default();
                        egui::Frame::none()
                            .fill(if selected {
                                p.bg_accent_muted
                            } else {
                                p.bg_default
                            })
                            .stroke(egui::Stroke::new(
                                if selected { 2.0_f32 } else { 1.0_f32 },
                                if selected {
                                    p.border_accent_emphasis
                                } else {
                                    p.border_default
                                },
                            ))
                            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                            .inner_margin(egui::Margin::same(6.0))
                            .show(ui, |ui| {
                                ui.set_width(256.0);
                                ui.vertical(|ui| {
                                    let tex =
                                        self.design.compare_thumbs.get(i).and_then(|t| t.clone());
                                    if let Some(tex) = tex {
                                        if ui
                                            .add(
                                                egui::ImageButton::new(egui::Image::new((
                                                    tex.id(),
                                                    egui::vec2(244.0, 244.0),
                                                )))
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.design.selected = i;
                                        }
                                    } else if self.design.compare_running {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(244.0, 244.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            primer::RADIUS_MEDIUM,
                                            p.bg_neutral_muted,
                                        );
                                        primer::caption(ui, "rendering 1024 px lit preview...");
                                    } else {
                                        primer::muted(ui, "preview unavailable");
                                    }
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        primer::caption(ui, format!("Variant {}", i + 1));
                                        if selected {
                                            primer::badge(
                                                ui,
                                                "selected",
                                                p.fg_success,
                                                p.bg_success_muted,
                                            );
                                        }
                                    });
                                    primer::caption(ui, &variant_meta);
                                    if primer::small_button_icon(
                                        ui,
                                        "Save this variant",
                                        "star-16",
                                    )
                                    .on_hover_text("Select this variant and save it to the library with the chosen star rating")
                                    .clicked()
                                    {
                                        select_and_save = Some(i);
                                    }
                                });
                            });
                    }
                });
                if count == 0 && !self.design.compare_running {
                    primer::muted(ui, "No variants are available to compare.");
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    primer::caption(ui, "STAR RATING");
                    for s in 0u8..=5 {
                        let label = if s == 0 {
                            "0".to_string()
                        } else {
                            format!("{s}")
                        };
                        if primer::small_button(ui, &label)
                            .on_hover_text(if s == 0 {
                                "No star rating".to_string()
                            } else {
                                format!("{s} star rating")
                            })
                            .clicked()
                        {
                            self.design.stars = s;
                        }
                    }
                    primer::badge(
                        ui,
                        &format!("{} star(s)", self.design.stars),
                        p.fg_muted,
                        p.bg_neutral_muted,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primer::primary_button_enabled(
                            ui,
                            true,
                            "Save variant to library",
                            Some("star-16"),
                        )
                        .on_hover_text("Write the selected variant project, a thumbnail and the star rating into the material library")
                        .clicked()
                        {
                            save_now = true;
                        }
                    });
                });
                if let Some(note) = &self.design.save_note {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Success, note);
                }
                if let Some(err) = &self.design.save_error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            }
        }
        if go_generate {
            self.design.tab = DesignTab::Generate;
        }
        if let Some(i) = select_and_save {
            self.design.selected = i;
            save_now = true;
        }
        if save_now {
            self.save_design_variant(ctx);
        }
    }

    pub(super) fn design_queue_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut start = false;
        let mut stop = false;
        let mut open_row: Option<usize> = None;
        ui.horizontal(|ui| {
            primer::caption(ui, "PROMPTS (ONE PER LINE)");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.design.queue_running {
                    if primer::small_button_enabled(ui, true, "Stop", Some("stop-16"))
                        .on_hover_text("Stop the working row; queued rows stay queued")
                        .clicked()
                    {
                        stop = true;
                    }
                } else if primer::primary_button_enabled(ui, true, "Run queue", Some("play-16"))
                    .on_hover_text("Build an editable graph for each prompt in sequence")
                    .clicked()
                {
                    start = true;
                }
            });
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.design.queue_text)
                .font(egui::FontId::monospace(12.0))
                .text_color(p.fg_default)
                .desired_width(f32::INFINITY)
                .desired_rows(3),
        );
        primer::caption(
            ui,
            "Each row runs the local recipe engine (one variant per prompt, seed 1). Blank lines and # comments are skipped. Open imports a finished row as a new project.",
        );
        if self.design.queue_running {
            ui.add_space(2.0);
            primer::progress_bar(ui, 0.5, ui.available_width().min(480.0));
        }
        if let Some(note) = &self.design.inserted_note {
            ui.add_space(2.0);
            primer::notice(ui, primer::NoticeKind::Success, note);
        }
        ui.add_space(4.0);
        if self.design.queue_rows.is_empty() {
            primer::card(ui)
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    primer::subheading(ui, "Multi-prompt queue");
                    primer::muted(
                        ui,
                        "Enter prompts above, one per line, then choose Run queue. Each row shows queued, working, done, fallback or failed. The working row can be stopped, and every finished row has an Open button.",
                    );
                    primer::caption(
                        ui,
                        "For command-line batches with variants, renders and a JSON report, run: glaze design --file prompts.txt --out DIR --variants 3 --render --json",
                    );
                });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("design-queue-rows")
                .max_height(400.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, row) in self.design.queue_rows.iter().enumerate() {
                        let (state_fg, state_bg) = match row.state {
                            DesignQueueState::Queued => (p.fg_muted, p.bg_neutral_muted),
                            DesignQueueState::Working => (p.fg_accent, p.bg_accent_muted),
                            DesignQueueState::Done => (p.fg_success, p.bg_success_muted),
                            DesignQueueState::Fallback => (p.fg_attention, p.bg_attention_muted),
                            DesignQueueState::Failed => (p.fg_danger, p.bg_danger_muted),
                        };
                        egui::Frame::none()
                            .fill(p.bg_default)
                            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                            .inner_margin(egui::Margin::same(8.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    primer::badge(ui, row.state.as_str(), state_fg, state_bg);
                                    ui.label(
                                        RichText::new(format!("{}. {}", i + 1, row.prompt))
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    if let Some(recipe) = &row.recipe {
                                        primer::badge(
                                            ui,
                                            recipe,
                                            p.fg_accent,
                                            p.bg_accent_muted,
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let can_open = row.project.is_some()
                                                && matches!(
                                                    row.state,
                                                    DesignQueueState::Done
                                                        | DesignQueueState::Fallback
                                                );
                                            if primer::small_button_enabled(
                                                ui,
                                                can_open,
                                                "Open",
                                                Some("project-16"),
                                            )
                                            .on_hover_text("Open this row as a new unsaved project in the editor (one undo step)")
                                            .clicked()
                                            {
                                                open_row = Some(i);
                                            }
                                        },
                                    );
                                });
                                if let Some(err) = &row.error {
                                    primer::caption(ui, err);
                                } else if let Some(note) = &row.note {
                                    primer::caption(ui, note);
                                }
                            });
                        ui.add_space(4.0);
                    }
                });
        }
        if start {
            self.start_design_queue(ctx);
        }
        if stop {
            self.stop_design_queue();
        }
        if let Some(i) = open_row {
            self.open_design_queue_row(i);
        }
    }
}
struct BlendRowVm {
    is_base: bool,
    layer_id: Option<String>,
    name: String,
    material: String,
    mode: String,
    opacity: f32,
    mask: Option<String>,
}

enum BlendEdit {
    Mode(String, String),
    Opacity(String, f32),
    Mask(String, Option<String>),
    Undo,
    Redo,
}

fn mask_candidates(project: &glaze_core::graph::Project) -> Vec<String> {
    let mut out: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| {
            matches!(
                n.node_type.as_str(),
                "fbm"
                    | "turbulence"
                    | "voronoi"
                    | "cells"
                    | "uniform"
                    | "levels"
                    | "blend_gray"
                    | "perlin"
                    | "ridged"
                    | "wave"
                    | "gradient"
                    | "checker"
                    | "bricks"
                    | "noise"
            )
        })
        .map(|n| n.id.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

impl GlazeApp {
    /// Write the current editor graph as a validated glaze-recipe v1 JSON file
    /// into the active recipes folder. Refuses empty or invalid graphs plainly.
    pub(super) fn save_recipe_from_panel(&mut self) {
        let project = self.editor.project().clone();
        let keywords: Vec<String> = self
            .design
            .save_recipe_keywords
            .split(|c| c == ',' || c == ';' || c == '\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let input = glaze_core::recipe_spec::SaveRecipeInput {
            id: None,
            name: Some(self.design.save_recipe_name.trim().to_string()),
            summary: None,
            keywords,
        };
        let dir = glaze_core::recipe_spec::recipes_dir();
        match glaze_core::recipe_spec::save_project_as_recipe(&project, &input, &dir) {
            Ok((spec, path)) => {
                let note = format!(
                    "Saved recipe {} ({}) with {} nodes, {} links and {} layer(s) to {}",
                    spec.id,
                    spec.name,
                    spec.template.nodes.len(),
                    spec.template.connections.len(),
                    spec.template.layers.len(),
                    path.display()
                );
                self.design.save_recipe_note = Some(note.clone());
                self.design.save_recipe_error = None;
                self.status = format!("Save as recipe: {note}");
            }
            Err(e) => {
                let msg = e.one_line();
                self.design.save_recipe_error = Some(msg.clone());
                self.design.save_recipe_note = None;
                self.status = format!("Save as recipe failed: {msg}");
            }
        }
        self.design.save_recipe_done = true;
    }

    pub(super) fn design_save_recipe_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let mut save_now = false;
        ui.add_space(6.0);
        primer::card(ui)
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    primer::paint_icon(ui.painter(), rect, "download-16", p.fg_muted);
                    ui.add_space(2.0);
                    primer::subheading(ui, "Save as recipe");
                    primer::badge(ui, "glaze-recipe v1", p.fg_accent, p.bg_accent_muted);
                });
                primer::caption(
                    ui,
                    "Save the current editor graph as a glaze-recipe v1 JSON file in the recipes folder. It keeps the recipe name, description, keywords, every node, every link and a params block. Saving validates the graph strictly first.",
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "NAME");
                    primer::text_edit(
                        ui,
                        &mut self.design.save_recipe_name,
                        "Recipe name (required)",
                        190.0,
                    );
                    primer::caption(ui, "KEYWORDS");
                    primer::text_edit(
                        ui,
                        &mut self.design.save_recipe_keywords,
                        "Comma separated, optional",
                        170.0,
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primer::primary_button_enabled(
                        ui,
                        true,
                        "Save as recipe",
                        Some("download-16"),
                    )
                    .on_hover_text(
                        "Validate the current graph and write <id>.json into the recipes folder",
                    )
                    .clicked()
                    {
                        save_now = true;
                    }
                    primer::caption(
                        ui,
                        "An unnamed recipe or an invalid graph is refused with a plain message.",
                    );
                });
                if let Some(note) = &self.design.save_recipe_note {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Success, note);
                }
                if let Some(err) = &self.design.save_recipe_error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        if save_now {
            self.save_recipe_from_panel();
        }
    }

    pub(super) fn design_blend_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut go_generate = false;
        let mut edits: Vec<BlendEdit> = Vec::new();
        let status = self.design.status;
        match status {
            DesignUiStatus::Empty => {
                primer::card(ui)
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "Blend stack is empty");
                        primer::muted(
                            ui,
                            "No material is loaded for blending. Generate a prompt such as \"rusty iron with brass rivets and worn leather\", then insert it and return here to edit one row per material.",
                        );
                        ui.add_space(4.0);
                        primer::caption(
                            ui,
                            "Rows show the mask, weight and blend mode for every material, including the base row. Every change is one undo step.",
                        );
                    });
                ui.add_space(6.0);
                if primer::small_button_icon(ui, "Go to Generate", "paintbrush-16").clicked() {
                    go_generate = true;
                }
            }
            DesignUiStatus::Loading => {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    "Building the blended layer stack and validating mask wiring...",
                );
                ui.add_space(4.0);
                primer::progress_bar(ui, 0.5, ui.available_width().min(480.0));
            }
            DesignUiStatus::Error => {
                if let Some(err) = &self.design.error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                primer::card(ui)
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "No blend to edit");
                        primer::muted(
                            ui,
                            "The last design request failed. Fix the prompt or seed in Generate, then return to Blend.",
                        );
                    });
                ui.add_space(6.0);
                if primer::small_button_icon(ui, "Go to Generate", "paintbrush-16").clicked() {
                    go_generate = true;
                }
            }
            DesignUiStatus::Done => {
                let (fallback_note, material_count) = self
                    .design
                    .result
                    .as_ref()
                    .map(|r| {
                        let note = r
                            .parsed
                            .blend_note
                            .clone()
                            .or_else(|| r.parsed.fallback.clone())
                            .or_else(|| {
                                if !r.parsed.matched {
                                    Some(format!(
                                        "No material recipe matched exactly; using the closest fallback {}.",
                                        r.parsed.recipe_name
                                    ))
                                } else {
                                    None
                                }
                            });
                        let count = r
                            .parsed
                            .blend
                            .as_ref()
                            .map(|b| b.material_count)
                            .unwrap_or(1);
                        (note, count)
                    })
                    .unwrap_or((None, 0));
                let is_fallback = fallback_note.is_some();
                if let Some(note) = &fallback_note {
                    primer::notice(ui, primer::NoticeKind::Warning, note);
                    ui.add_space(4.0);
                }
                let project = self.editor.project();
                let candidates = mask_candidates(project);
                let mut rows: Vec<BlendRowVm> = Vec::new();
                if let Some(base) = project.base_material_node() {
                    let base_name = self
                        .design
                        .result
                        .as_ref()
                        .map(|r| r.parsed.recipe_name.clone())
                        .unwrap_or_else(|| base.id.clone());
                    rows.push(BlendRowVm {
                        is_base: true,
                        layer_id: None,
                        name: base_name,
                        material: base.id.clone(),
                        mode: "normal".to_string(),
                        opacity: 1.0,
                        mask: None,
                    });
                    for layer in &project.layers {
                        rows.push(BlendRowVm {
                            is_base: false,
                            layer_id: Some(layer.id.clone()),
                            name: layer.name.clone(),
                            material: layer.material.clone(),
                            mode: layer.mode.clone(),
                            opacity: layer.opacity,
                            mask: layer.mask.as_ref().map(|m| m.from_node.clone()),
                        });
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    primer::badge(
                        ui,
                        &format!("{} row(s)", rows.len()),
                        p.fg_accent,
                        p.bg_accent_muted,
                    );
                    if material_count > 1 {
                        primer::badge(
                            ui,
                            &format!("{material_count} materials"),
                            p.fg_success,
                            p.bg_success_muted,
                        );
                    }
                    if is_fallback {
                        primer::badge(ui, "fallback row", p.fg_attention, p.bg_attention_muted);
                    }
                    primer::caption(
                        ui,
                        "One row per material. Base is the unmasked bottom material; each layer row has a gray mask, weight and blend mode.",
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let undo_depth = self.editor.undo_depth();
                    let redo_depth = self.editor.redo_depth();
                    primer::badge(
                        ui,
                        &format!("undo depth {undo_depth}"),
                        p.fg_muted,
                        p.bg_neutral_muted,
                    );
                    if primer::small_button_enabled(ui, undo_depth > 0, "Undo", Some("undo-16"))
                        .on_hover_text("Undo the last mask, weight or blend mode change (Ctrl+Z)")
                        .clicked()
                    {
                        edits.push(BlendEdit::Undo);
                    }
                    if primer::small_button_enabled(ui, redo_depth > 0, "Redo", Some("redo-16"))
                        .on_hover_text("Redo the last blend edit (Ctrl+Shift+Z)")
                        .clicked()
                    {
                        edits.push(BlendEdit::Redo);
                    }
                    primer::caption(ui, "Each edit is one undo step.");
                });
                ui.add_space(4.0);
                if rows.is_empty() {
                    primer::card(ui)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            primer::subheading(ui, "No blend graph in the editor");
                            primer::muted(
                                ui,
                                "The design result has no material graph in the editor yet. Use Generate, then Insert as new project, to edit blend rows.",
                            );
                        });
                    ui.add_space(6.0);
                    if primer::small_button_icon(ui, "Go to Generate", "paintbrush-16").clicked() {
                        go_generate = true;
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("design-blend-rows")
                        .max_height(430.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (idx, row) in rows.iter().enumerate() {
                                egui::Frame::none()
                                    .fill(p.bg_default)
                                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                                    .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                                    .inner_margin(egui::Margin::same(8.0))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(&row.name)
                                                    .font(primer::semibold_font(primer::TEXT_SM))
                                                    .color(p.fg_default),
                                            );
                                            if row.is_base {
                                                primer::badge(
                                                    ui,
                                                    "base",
                                                    p.fg_accent,
                                                    p.bg_accent_muted,
                                                );
                                            } else {
                                                primer::badge(
                                                    ui,
                                                    &format!("layer {}", idx),
                                                    p.fg_muted,
                                                    p.bg_neutral_muted,
                                                );
                                            }
                                            primer::badge(
                                                ui,
                                                &row.material,
                                                p.fg_muted,
                                                p.bg_neutral_muted,
                                            );
                                            if row.is_base && is_fallback {
                                                primer::badge(
                                                    ui,
                                                    "fallback",
                                                    p.fg_attention,
                                                    p.bg_attention_muted,
                                                );
                                            }
                                        });
                                        ui.add_space(2.0);
                                        if row.is_base {
                                            ui.horizontal_wrapped(|ui| {
                                                primer::caption(ui, "MASK");
                                                primer::badge(
                                                    ui,
                                                    "Base - unmasked",
                                                    p.fg_muted,
                                                    p.bg_neutral_muted,
                                                );
                                                primer::caption(ui, "WEIGHT");
                                                primer::badge(
                                                    ui,
                                                    &format!("{:.2}", row.opacity),
                                                    p.fg_muted,
                                                    p.bg_neutral_muted,
                                                );
                                                primer::caption(ui, "MODE");
                                                primer::badge(
                                                    ui,
                                                    &row.mode,
                                                    p.fg_muted,
                                                    p.bg_neutral_muted,
                                                );
                                            });
                                        } else if let Some(layer_id) = &row.layer_id {
                                            let mut mask = row.mask.clone();
                                            let extra_mask = mask
                                                .as_ref()
                                                .filter(|c| !candidates.contains(*c))
                                                .cloned();
                                            let mut mode = row.mode.clone();
                                            let mut weight = row.opacity.clamp(0.0, 1.0);
                                            ui.horizontal_wrapped(|ui| {
                                                primer::caption(ui, "MASK");
                                                let mask_label =
                                                    mask.clone().unwrap_or_else(|| "None".to_string());
                                                egui::ComboBox::from_id_salt(format!(
                                                    "blend-mask-{layer_id}"
                                                ))
                                                .selected_text(mask_label)
                                                .width(150.0)
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(
                                                        &mut mask,
                                                        None,
                                                        "None (unmasked)",
                                                    );
                                                    for cand in &candidates {
                                                        ui.selectable_value(
                                                            &mut mask,
                                                            Some(cand.clone()),
                                                            cand,
                                                        );
                                                    }
                                                    if let Some(cur) = &extra_mask {
                                                        ui.selectable_value(
                                                            &mut mask,
                                                            Some(cur.clone()),
                                                            cur,
                                                        );
                                                    }
                                                })
                                                .response
                                                .on_hover_text(
                                                    "Pick a grayscale node output as this layer's mask",
                                                );
                                                primer::caption(ui, "WEIGHT");
                                                ui.add(
                                                    egui::Slider::new(&mut weight, 0.0..=1.0)
                                                        .show_value(true)
                                                        .fixed_decimals(2),
                                                )
                                                ;
                                                primer::caption(ui, "MODE");
                                                egui::ComboBox::from_id_salt(format!(
                                                    "blend-mode-{layer_id}"
                                                ))
                                                .selected_text(mode.clone())
                                                .width(96.0)
                                                .show_ui(ui, |ui| {
                                                    for m in
                                                        glaze_core::layers::LAYER_BLEND_MODES
                                                    {
                                                        ui.selectable_value(
                                                            &mut mode,
                                                            m.to_string(),
                                                            m,
                                                        );
                                                    }
                                                })
                                                .response
                                                .on_hover_text("Layer blend mode");
                                            });
                                            if mask != row.mask {
                                                edits.push(BlendEdit::Mask(layer_id.clone(), mask));
                                            }
                                            if (weight - row.opacity).abs() > 0.0001 {
                                                edits.push(BlendEdit::Opacity(
                                                    layer_id.clone(),
                                                    weight,
                                                ));
                                            }
                                            if mode != row.mode {
                                                edits.push(BlendEdit::Mode(layer_id.clone(), mode));
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        });
                }
                if let Some(note) = &self.design.blend_edit_error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, note);
                }
                primer::caption(
                    ui,
                    "Mask, weight and blend mode edits apply to the editor graph immediately and undo with Ctrl+Z or the Undo button above.",
                );
            }
        }
        if go_generate {
            self.design.tab = DesignTab::Generate;
        }
        for edit in edits {
            let res: std::result::Result<(), glaze_core::GlazeError> = match edit {
                BlendEdit::Mode(id, mode) => self.editor.set_layer_mode(&id, &mode),
                BlendEdit::Opacity(id, opacity) => self.editor.set_layer_opacity(&id, opacity),
                BlendEdit::Mask(id, node) => self.editor.set_layer_mask(
                    &id,
                    node.map(|n| glaze_core::graph::PortRef::new(n, "out")),
                ),
                BlendEdit::Undo => {
                    self.editor.undo();
                    Ok(())
                }
                BlendEdit::Redo => {
                    self.editor.redo();
                    Ok(())
                }
            };
            match res {
                Ok(()) => {
                    self.design.blend_edit_error = None;
                }
                Err(e) => {
                    self.design.blend_edit_error = Some(e.one_line());
                }
            }
        }
        let _ = ctx;
    }
}
