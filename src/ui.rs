use crate::{library::*, Result};
use eframe::egui::*;
use std::{collections::HashMap, path::PathBuf, process::Command};
const MINT: Color32 = Color32::from_rgb(110, 226, 194);
const SUB: Color32 = Color32::from_rgb(157, 171, 193);
const BG: Color32 = Color32::from_rgb(19, 23, 32);
const PANEL: Color32 = Color32::from_rgb(27, 33, 45);
pub(crate) mod workshop;
struct Studio {
    workshop: workshop::Workshop,
    lib: Library,
    query: String,
    fav: bool,
    tab: usize,
    textures: HashMap<String, TextureHandle>,
    status: String,
    confirm: bool,
    login: bool,
    smoke: bool,
}
fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).strong().color(BG))
            .fill(MINT)
            .min_size(vec2(122., 34.)),
    )
    .clicked()
}
fn action(ui: &mut Ui, label: &str) -> bool {
    ui.add(Button::new(label).min_size(vec2(0., 32.))).clicked()
}
fn subtitle(ui: &mut Ui, label: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(label).color(MINT).strong());
    ui.add_space(4.);
}
fn slider(ui: &mut Ui, label: &str, value: &mut f32, min: f32, max: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([108., 22.], Label::new(label));
        ui.add(Slider::new(value, min..=max).fixed_decimals(2));
    });
}
fn show_style(ui: &mut Ui, it: &mut Item) {
    ui.horizontal_wrapped(|ui| {
        let a = &mut it.style;
        ui.checkbox(&mut a.mouse_enabled, "Движение от мыши");
        ui.add_enabled_ui(a.mouse_enabled, |ui| {
            let mut percent = a.parallax * 100.;
            if ui
                .add(
                    Slider::new(&mut percent, 0.0..=100.0)
                        .suffix(" %")
                        .fixed_decimals(0),
                )
                .changed()
            {
                a.parallax = percent / 100.;
            }
        });
        if ui.small_button("Слабое").clicked() {
            a.mouse_enabled = true;
            a.parallax = 0.15;
        }
        if ui.small_button("Обычное").clicked() {
            a.mouse_enabled = true;
            a.parallax = 1.;
        }
    });
    project_options(ui, it);
    let a = &mut it.style;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        ui.spacing_mut().slider_width = (ui.available_width() - 174.).clamp(55., 220.);
        subtitle(ui, "Изображение");
        if it.kind != "temple" {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut a.fit, 0, "Заполнить");
                ui.selectable_value(&mut a.fit, 1, "Вписать");
                ui.selectable_value(&mut a.fit, 2, "Растянуть");
            });
        }
        slider(ui, "Масштаб", &mut a.zoom, 1., 2.5);
        slider(ui, "Яркость", &mut a.brightness, 0.1, 2.);
        slider(ui, "Контраст", &mut a.contrast, 0., 2.);
        slider(ui, "Насыщенность", &mut a.saturation, 0., 2.);
        ui.horizontal(|ui| {
            ui.label("Оттенок");
            ui.color_edit_button_srgb(&mut a.tint);
        });
        subtitle(ui, "Реакция на системный звук");
        ui.checkbox(&mut a.reactive, "Анализировать звук Windows");
        if a.reactive {
            slider(ui, "Импульс", &mut a.response, 0., 1.);
        }
        subtitle(ui, "Движение");
        slider(ui, "Скорость", &mut a.speed, 0.1, 2.);

        if it.kind == "temple" || !it.audio_key.is_empty() {
            subtitle(ui, "Звук");
            ui.checkbox(&mut a.sound, "Звук сцены");
            ui.add_enabled_ui(a.sound, |ui| {
                ui.add(Slider::new(&mut a.volume, 0..=100).suffix(" %"));
            });
        }
        let ui = &mut cols[1];
        ui.spacing_mut().slider_width = (ui.available_width() - 174.).clamp(55., 220.);
        subtitle(ui, "Часы");
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut a.clock, "Показывать");
            ui.checkbox(&mut a.military, "24 часа");
        });
        ui.add_enabled_ui(a.clock, |ui| {
            slider(ui, "Размер", &mut a.size, 0.2, 1.6);
            slider(ui, "По горизонтали", &mut a.x, 0., 1.);
            slider(ui, "По вертикали", &mut a.y, 0., 1.);
            slider(ui, "Видимость", &mut a.opacity, 0., 2.);
        });
        subtitle(ui, "Эффекты");
        ui.checkbox(&mut a.weather, "Погода и частицы");
        ui.add_enabled_ui(a.weather, |ui| {
            slider(ui, "Дождь", &mut a.rain, 0., 3.);
            slider(ui, "Туман", &mut a.fog, 0., 2.);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut a.flash, "Вспышки");
                ui.checkbox(&mut a.leaves, "Листья");
                if it.kind == "temple" {
                    ui.checkbox(&mut a.birds, "Птицы");
                }
            });
        });
    });
    ui.add_space(12.);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if action(ui, "Запомнить пресет") {
            it.preset = Some(a.clone());
        }
        if ui
            .add_enabled(it.preset.is_some(), Button::new("Восстановить"))
            .clicked()
        {
            *a = it.preset.clone().unwrap();
        }
        if action(ui, "Сбросить") {
            *a = crate::library::Style::default();
            if it.kind != "temple" {
                a.clock = false;
                a.weather = false;
                a.parallax = if it.kind == "scene" { 1. } else { 0. };
            }
        }
    });
}
fn texture(
    ctx: &Context,
    cache: &mut HashMap<String, TextureHandle>,
    it: &Item,
) -> Option<TextureId> {
    if let Some(t) = cache.get(&it.id) {
        return Some(t.id());
    }
    let img = image::open(it.dir().join("thumb.jpg")).ok()?.into_rgba8();
    let tex = ctx.load_texture(
        &it.id,
        ColorImage::from_rgba_unmultiplied([img.width() as _, img.height() as _], &img),
        TextureOptions::LINEAR,
    );
    let id = tex.id();
    cache.insert(it.id.clone(), tex);
    Some(id)
}
fn poster(ui: &mut Ui, tex: Option<TextureId>, width: f32) {
    let dim = vec2(width, width * 9. / 16.);
    if let Some(id) = tex {
        ui.add(Image::new((id, dim)).corner_radius(6.));
    } else {
        ui.allocate_space(dim);
    }
}
impl Studio {
    fn add(&mut self, paths: Vec<PathBuf>) {
        let mut errors = vec![];
        let mut total = 0;
        for path in paths {
            match import(&path) {
                Ok(it) => {
                    self.lib.current = it.id.clone();
                    self.lib.items.insert(0, it);
                    total += 1;
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        self.fav = false;
        self.query.clear();
        self.tab = 0;
        self.confirm = false;
        self.status = if let Err(e) = self.lib.store() {
            e.to_string()
        } else {
            format!("Добавлено файлов  ·  {total}     {}", errors.join(" / "))
        };
    }
    fn launch(&self, preview: bool) -> Result<()> {
        if self.lib.items.is_empty() {
            return Err("Сначала добавьте обои".into());
        }
        self.lib.store()?;
        if preview && crate::refresh_preview() {
            return Ok(());
        }
        if !preview {
            save(&root().join("active.json"), &self.lib)?;
            if crate::signal(2) {
                return Ok(());
            }
        }
        Command::new(std::env::current_exe()?)
            .arg(if preview { "--preview" } else { "--play" })
            .spawn()?;
        Ok(())
    }
    fn settings(&mut self, ui: &mut Ui) {
        ui.heading("Воспроизведение");
        if ui.checkbox(&mut self.login, "Запускать последние применённые обои при входе в Windows").changed() {
            if let Err(e) = crate::startup::update(Some(self.login)) {
                self.login = !self.login;
                self.status = format!("Ошибка автозапуска: {e}");
            }
        }
        display_picker(ui, &mut self.lib.monitor);
        subtitle(ui, "Производительность");
        ui.horizontal_wrapped(|ui| {
            for fps in [15, 24, 30, 45, 60, 90, 120] {
                ui.selectable_value(&mut self.lib.fps, fps, format!("{fps} FPS"));
            }
        });
        ui.checkbox(
            &mut self.lib.auto,
            "Пауза при запуске полноэкранного приложения",
        );
        ui.checkbox(
            &mut self.lib.battery,
            "Приостанавливать при работе от батареи",
        );
        ui.add_space(10.);
        ui.separator();
        subtitle(ui, "Правила для активного окна");
        ui.label(
            RichText::new(
                "Выберите EXE игры или программы. Правило действует, пока её окно активно.",
            )
            .color(SUB),
        );
        let mut remove = None;
        for (i, (name, mode)) in self.lib.rules.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(name.as_str());
                ui.selectable_value(mode, 1, "Пауза");
                ui.selectable_value(mode, 2, "Без звука");
                ui.selectable_value(mode, 3, "Продолжать");
                if ui.small_button("Убрать").clicked() {
                    remove = Some(i)
                }
            });
        }
        if let Some(i) = remove {
            self.lib.rules.remove(i);
        }
        if action(ui, "Добавить правило") {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Приложение", &["exe"])
                .pick_file()
            {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !self
                        .lib
                        .rules
                        .iter()
                        .any(|r| r.0.eq_ignore_ascii_case(name))
                    {
                        self.lib.rules.push((name.into(), 1));
                    }
                }
            }
        }
        ui.separator();
        subtitle(ui, "Плейлист");
        ui.checkbox(&mut self.lib.playlist, "Автоматически менять обои");
        ui.horizontal_wrapped(|ui| {
            ui.label("Интервал");
            for (t, s) in [
                (15, "15 сек"),
                (60, "1 мин"),
                (300, "5 мин"),
                (900, "15 мин"),
                (3600, "1 час"),
                (86400, "Сутки"),
            ] {
                ui.selectable_value(&mut self.lib.interval, t, s);
            }
        });
        ui.checkbox(&mut self.lib.shuffle, "В случайном порядке");
        ui.label(RichText::new("Если ничего не отмечено, участвует вся библиотека. Во время паузы таймер останавливается.").color(SUB));
        let mut swap = None;
        for (i, it) in self.lib.items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("↑").clicked() && i > 0 {
                    swap = Some(i)
                }
                ui.checkbox(&mut it.listed, &it.title);
            });
        }
        if let Some(i) = swap {
            self.lib.items.swap(i, i - 1)
        }
        ui.add_space(12.);
        ui.label("Нажмите «Применить», чтобы передать настройки проигрывателю.");
        if action(ui, "Открыть папку библиотеки") {
            let _ = Command::new("explorer.exe").arg(root()).spawn();
        }
    }
    fn editor(&mut self, ui: &mut Ui) {
        if ui.checkbox(&mut self.login, "Запускать последние применённые обои при входе в Windows").changed() {
            if let Err(e) = crate::startup::update(Some(self.login)) {
                self.login = !self.login;
                self.status = format!("Ошибка автозапуска: {e}");
            }
        }
        display_picker(ui, &mut self.lib.monitor);
        ui.add_space(6.);
        let Some(idx) = self
            .lib
            .items
            .iter()
            .position(|it| it.id == self.lib.current)
        else {
            ui.heading("Добавьте первые обои");
            ui.label("Перетащите файл в окно или выберите «Импорт».");
            return;
        };
        let it = &mut self.lib.items[idx];
        ui.horizontal(|ui| {
            poster(
                ui,
                texture(ui.ctx(), &mut self.textures, it),
                ui.available_width().min(760.) * 0.36,
            );
            ui.vertical(|ui| {
                ui.add(
                    TextEdit::singleline(&mut it.title)
                        .font(TextStyle::Heading)
                        .desired_width(ui.available_width()),
                );
                ui.label(
                    RichText::new(format!("{}    /    {}", it.label(), it.ext.to_uppercase()))
                        .color(SUB),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut it.favorite, "Избранное");
                    ui.checkbox(&mut it.listed, "Плейлист");
                });
                ui.horizontal_wrapped(|ui| {
                    if action(ui, "Экспорт ZIP") {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Экспорт проекта Wallpaper")
                            .set_file_name("Rustpaper.zip")
                            .add_filter("Rustpaper", &["zip"])
                            .save_file()
                        {
                            self.status = export(it, &path)
                                .map(|_| "Проект экспортирован".to_string())
                                .unwrap_or_else(|e| e.to_string());
                        }
                    }
                    if action(ui, "Убрать из списка") {
                        self.confirm = true;
                    }
                });
            });
        });
        if self.confirm {
            ui.label("Убрать из библиотеки? Файлы останутся на диске.");
            if ui.button("Да, убрать").clicked() {
                self.lib.items.remove(idx);
                self.lib.current = self
                    .lib
                    .items
                    .first()
                    .map(|x| x.id.clone())
                    .unwrap_or_default();
                self.confirm = false;
                return;
            }
            if ui.button("Отмена").clicked() {
                self.confirm = false;
            }
        }
        ui.add_space(10.);
        ui.separator();
        show_style(ui, &mut self.lib.items[idx]);
    }
}
impl eframe::App for Studio {
    fn on_exit(&mut self, _: Option<&glow::Context>) {
        if !self.smoke {
            let _ = self.lib.store();
        }
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|x| x.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add(dropped)
        }
        TopBottomPanel::top("top")
            .frame(Frame::new().fill(PANEL).inner_margin(14))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Rustpaper").size(23.).strong().color(MINT));
                    ui.add_space(20.);
                    ui.selectable_value(&mut self.tab, 0, "Библиотека");
                    ui.selectable_value(&mut self.tab, 2, "Мастерская");
                    ui.selectable_value(&mut self.tab, 1, "Плейлист и настройки");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary(ui, "+  Импорт") {
                            if let Some(files) = rfd::FileDialog::new()
                                .add_filter(
                                    "Обои",
                                    &[
                                        "zip", "json", "jpg", "jpeg", "png", "webp", "bmp", "gif",
                                        "mp4", "m4v", "mov", "wmv", "webm", "obj", "glb", "mdl",
                                    ],
                                )
                                .pick_files()
                            {
                                self.add(files)
                            }
                        }
                        if action(ui, "Папка проекта") {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.add(vec![p])
                            }
                        }
                    });
                });
            });
        if self.tab == 2 {
            CentralPanel::default()
                .frame(Frame::new().fill(BG).inner_margin(14))
                .show(ctx, |ui| {
                    if let Some(path) = self.workshop.show(ui) {
                        let before = self.lib.items.len();
                        self.add(vec![path]);
                        if self.lib.items.len() > before {
                            self.status = self
                                .launch(false)
                                .map(|_| "Обои добавлены, команда отправлена проигрывателю".into())
                                .unwrap_or_else(|e| e.to_string());
                        }
                    }
                });
            if self.smoke {
                self.screenshot(ctx);
            }
            return;
        }
        self.workshop.leave();
        TopBottomPanel::bottom("bottom")
            .frame(Frame::new().fill(PANEL).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Применить") {
                        self.status = self
                            .launch(false)
                            .map(|_| "Команда отправлена проигрывателю".into())
                            .unwrap_or_else(|e| e.to_string());
                    }
                    if action(ui, "Предпросмотр") {
                        self.status = self
                            .launch(true)
                            .map(|_| "Предпросмотр в отдельном окне".into())
                            .unwrap_or_else(|e| e.to_string());
                    }
                    if action(ui, "Сохранить") {
                        self.status = self
                            .lib
                            .store()
                            .map(|_| "Настройки сохранены".into())
                            .unwrap_or_else(|e| e.to_string());
                    }
                    ui.separator();
                    for (label, cmd) in [
                        ("Назад", 4),
                        ("Пауза / пуск", 5),
                        ("Далее", 3),
                        ("Остановить", 6),
                    ] {
                        if action(ui, label) {
                            self.status = if crate::signal(cmd) {
                                "Команда отправлена".into()
                            } else {
                                "Сначала примените обои".into()
                            };
                        }
                    }
                });
                ui.label(RichText::new(&self.status).color(SUB));
            });
        SidePanel::left("items")
            .exact_width(255.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Коллекция  ·  {}", self.lib.items.len())).strong(),
                    );
                });
                ui.add(TextEdit::singleline(&mut self.query).hint_text("Поиск по названию"));
                ui.checkbox(&mut self.fav, "Только избранное");
                ui.add_space(6.);
                ScrollArea::vertical().show(ui, |ui| {
                    for it in &self.lib.items {
                        if self.fav && !it.favorite
                            || !it.title.to_lowercase().contains(&self.query.to_lowercase())
                        {
                            continue;
                        }
                        let active = it.id == self.lib.current;
                        let frame = Frame::new()
                            .fill(if active {
                                Color32::from_rgb(42, 72, 76)
                            } else {
                                BG
                            })
                            .corner_radius(8.)
                            .inner_margin(8);
                        let response = frame
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let width = ui.available_width();
                                let rect = Rect::from_min_size(
                                    ui.next_widget_position(),
                                    vec2(width, width * 9. / 16.),
                                );
                                if ui.is_rect_visible(rect) {
                                    poster(ui, texture(ctx, &mut self.textures, it), width);
                                } else {
                                    ui.allocate_space(rect.size());
                                }
                                ui.label(RichText::new(&it.title).strong().color(if active {
                                    MINT
                                } else {
                                    Color32::WHITE
                                }));
                                ui.label(RichText::new(it.label()).small().color(SUB));
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if response.clicked() {
                            self.lib.current = it.id.clone();
                            self.confirm = false;
                            self.tab = 0;
                        }
                        ui.add_space(7.);
                    }
                });
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(18))
            .show(ctx, |ui| {
                ScrollArea::vertical().id_salt("properties").show(ui, |ui| {
                    if self.tab == 1 {
                        self.settings(ui)
                    } else {
                        self.editor(ui)
                    }
                });
            });
        if self.smoke {
            self.screenshot(ctx);
        }
    }
}
impl Studio {
    fn screenshot(&self, ctx: &Context) {
        let mut done = false;
        ctx.input(|i| {
            for event in &i.events {
                if let Event::Screenshot { image, .. } = event {
                    let pixels: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    done = image::save_buffer(
                        "Wallpaper-library.png",
                        &pixels,
                        image.width() as _,
                        image.height() as _,
                        image::ColorType::Rgba8,
                    )
                    .is_ok();
                }
            }
        });
        if done {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            ctx.request_repaint();
        }
    }
}
pub fn run(lib: Library, smoke: bool) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1130., 790.])
            .with_min_inner_size([890., 600.])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Rustpaper  •  Библиотека",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(Theme::Dark);
            let mut style = (*cc.egui_ctx.style()).clone();
            style.visuals = Visuals::dark();
            style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(212, 222, 235);
            style.visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(215, 225, 238);
            style.visuals.selection.bg_fill = Color32::from_rgb(36, 103, 100);
            style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(47, 57, 75);
            style.spacing.item_spacing = vec2(8., 7.);
            style.spacing.button_padding = vec2(10., 6.);
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
            cc.egui_ctx.set_style(style);
            Ok(Box::new(Studio {
                lib,
                login: crate::startup::update(None).unwrap_or(false),
                smoke,
                tab: if smoke && std::env::args().any(|a| a == "--workshop") {
                    2
                } else {
                    0
                },
                workshop: Default::default(),
                query: String::new(),
                fav: false,
                textures: HashMap::new(),
                confirm: false,
                status:
                    "Перетащите файлы в окно. После закрытия библиотеки обои продолжат работать."
                        .into(),
            }))
        }),
    )?;
    Ok(())
}
fn project_options(ui: &mut Ui, it: &mut Item) {
    if it.ext != "zip" {
        return;
    }
    let a = &mut it.style;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut a.original, "Слои и шейдеры из проекта");
        ui.add_enabled_ui(a.original, |ui| {
            ui.checkbox(&mut a.scripts, "SceneScript");
        });
        if ui.button("Отчёт рендера").clicked() {
            let file = root().join("scene-report.txt");
            if file.exists() {
                let _ = Command::new("notepad.exe").arg(file).spawn();
            } else {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("no_report"), true));
            }
        }
    });
    if ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::new("no_report")) == Some(true))
        && !root().join("scene-report.txt").exists()
    {
        ui.label("Сначала откройте предпросмотр сцены.");
    }
    if !a.original {
        ui.label("Используется резервный режим.");
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Разрешение сцены");
        for (limit, title) in [(1280, "HD"), (1920, "Full HD"), (2560, "QHD"), (3840, "4K")] {
            ui.selectable_value(&mut a.quality, limit, title);
        }
    });
    let mut props: Vec<_> = it.schema.as_object().into_iter().flatten().collect();
    props.sort_by_key(|(_, p)| p["order"].as_i64().unwrap_or(0));
    if !props.is_empty() {
        ui.collapsing("Свойства проекта Wallpaper Engine", |ui| {
            for (key, p) in props {
                let name = p["text"]
                    .as_str()
                    .filter(|s| !s.starts_with("ui_") && !s.is_empty())
                    .unwrap_or(key);
                if it.kind == "temple" && matches!(key.as_str(), "clock" | "_24hformat") {
                    continue;
                }
                let mut v = a.props.get(key).unwrap_or(&p["value"]).clone();
                let before = v.clone();
                ui.push_id(key, |ui| match p["type"].as_str().unwrap_or("") {
                    "bool" | "checkbox" => {
                        let mut b = v.as_bool().unwrap_or(false);
                        if ui.checkbox(&mut b, name).changed() {
                            v = b.into()
                        }
                    }
                    "slider" => {
                        let mut x = v.as_f64().unwrap_or(0.);
                        let min = p["min"].as_f64().unwrap_or(0.);
                        let max = p["max"].as_f64().unwrap_or(100.);
                        if ui.add(Slider::new(&mut x, min..=max).text(name)).changed() {
                            v = x.into()
                        }
                    }
                    "combo" => {
                        let title = |o: &serde_json::Value| {
                            o["label"]
                                .as_str()
                                .or_else(|| o["text"].as_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| o["value"].to_string())
                        };
                        let opts = p["options"].as_array().cloned().unwrap_or_default();
                        let current = opts
                            .iter()
                            .find(|o| o["value"] == v)
                            .map(title)
                            .unwrap_or_else(|| v.to_string());
                        ComboBox::from_label(name)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for o in &opts {
                                    ui.selectable_value(&mut v, o["value"].clone(), title(o));
                                }
                            });
                    }
                    "color" => {
                        let c = crate::effects::nums(&v);
                        if c.len() >= 3 {
                            let mut rgb = [c[0], c[1], c[2]];
                            ui.horizontal(|ui| {
                                if ui.color_edit_button_rgb(&mut rgb).changed() {
                                    v = format!("{} {} {}", rgb[0], rgb[1], rgb[2]).into()
                                }
                                ui.label(name);
                            });
                        }
                    }
                    "textinput" | "text" => {
                        let mut s = v.as_str().unwrap_or("").to_string();
                        ui.horizontal(|ui| {
                            ui.label(name);
                            if ui.text_edit_singleline(&mut s).changed() {
                                v = s.into()
                            }
                        });
                    }
                    _ => {
                        ui.weak(format!("{name} · тип не поддерживается"));
                    }
                });
                if before != v {
                    a.props[key] = v
                }
            }
            ui.weak(
                "Свойства влияют на вывод, если подключены к поддерживаемому слою или скрипту.",
            );
        });
    }
}

fn display_picker(ui: &mut Ui, monitor: &mut usize) {
    let screens = crate::displays();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Экран").color(MINT).strong());
        for (i, r) in screens.iter().enumerate() {
            let pos = if i == 0 {
                "основной"
            } else if r.right <= 0 {
                "слева"
            } else if r.left >= screens[0].right {
                "справа"
            } else if r.top < 0 {
                "сверху"
            } else {
                "снизу"
            };
            ui.selectable_value(monitor, i, format!("{} · {}", i + 1, pos))
                .on_hover_text(format!(
                    "{} × {}  ·  ({}, {})",
                    r.right - r.left,
                    r.bottom - r.top,
                    r.left,
                    r.top
                ));
        }
        if screens.len() > 1 {
            ui.selectable_value(monitor, 98, "Повторить на всех");
            ui.selectable_value(monitor, 99, "Растянуть");
        }
    });
}

