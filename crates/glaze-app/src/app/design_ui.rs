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
                .max_height(430.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for idx in visible {
                        let r = &self.design.recipe_rows[idx];
                        egui::Frame::none()
                            .fill(p.bg_default)
                            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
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
        if refresh {
            self.refresh_design_recipes();
        }
        if let Some(prompt) = use_prompt {
            self.design.prompt = prompt;
            self.design.tab = DesignTab::Generate;
            self.start_design(ctx);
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
