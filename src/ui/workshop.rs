use super::*;
#[path = "sources.rs"]
pub(crate) mod sources;
use std::{os::windows::process::CommandExt, sync::mpsc};
#[derive(Default)]
pub(super) struct Workshop {
    pending: Option<(String, mpsc::Receiver<std::result::Result<PathBuf, String>>)>,
    notice: String,
    query: String,
    page: u32,
    sort: usize,
    cards: Vec<Card>,
    message: String,
    rx: Option<mpsc::Receiver<EventMsg>>,
    started: bool,
    saved: Vec<(String, String)>,
}
struct Card {
    id: String,
    title: String,
    image: Option<TextureHandle>,
}
enum EventMsg {
    List(Vec<(String, String)>),
    Picture(usize, ColorImage),
    Error(String),
}
fn fetch(args: &[&str]) -> Option<Vec<u8>> {
    let out =
        Command::new(PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe"))
            .creation_flags(0x08000000)
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--max-time",
                "18",
                "--max-filesize",
                "6000000",
            ])
            .args(args)
            .output()
            .ok()?;
    out.status.success().then_some(out.stdout)
}
fn catalog(q: &str, page: u32, sort: usize) -> Option<Vec<(String, String)>> {
    let url=format!("https://steamcommunity.com/workshop/browse/?appid=431960&section=readytouseitems&browsesort={}&p={page}",["trend","mostrecent","totaluniquesubscribers"][sort]);
    let html = String::from_utf8(fetch(&[
        "-G",
        "--data-urlencode",
        &format!("searchtext={q}"),
        &url,
    ])?)
    .ok()?;
    Some(parse_catalog(&html))
}
fn parse_catalog(html: &str) -> Vec<(String, String)> {
    let re=regex::Regex::new(r#"filedetails/\?id=(\d+)[^>]+><img src="https://images.steamusercontent.com/ugc/([A-Za-z0-9/]+)\?[^"]*" alt="([^"]*)""#).unwrap();
    re.captures_iter(html)
        .take(30)
        .map(|c| {
            (
                c[1].to_owned(),
                format!(
                    "{}\n{}",
                    &c[2],
                    c[3].replace("&quot;", "\"")
                        .replace("&#39;", "'")
                        .replace("&amp;", "&")
                        .replace("&lt;", "<")
                        .replace("&gt;", ">")
                ),
            )
        })
        .collect()
}
fn picture(path: &str) -> Option<ColorImage> {
    let bytes = fetch(&[&format!(
        "https://images.steamusercontent.com/ugc/{path}?imw=322&imh=322&ima=fit&impolicy=Letterbox"
    )])?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    let im = reader.decode().ok()?.thumbnail(322, 322).into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [im.width() as _, im.height() as _],
        &im,
    ))
}
impl Workshop {
    pub(super) fn leave(&mut self) {
        self.pending = None;
    }

    fn load(&mut self, ctx: Context, page: u32) {
        self.page = page;
        self.cards.clear();
        self.message = "Загрузка…".into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let (q, sort, saved) = (self.query.trim().to_owned(), self.sort, self.saved.clone());
        std::thread::spawn(move || {
            let list = if sort == 4 || sources::valid(&q) {
                sources::cards(&q)
            } else if sort == 3 {
                Some(
                    saved
                        .into_iter()
                        .filter(|(_, s)| s.to_lowercase().contains(&q.to_lowercase()))
                        .collect(),
                )
            } else {
                catalog(&q, page, sort)
            };
            let Some(items) = list else {
                let _ = tx.send(EventMsg::Error(
                    "Steam недоступен. Проверьте подключение и повторите поиск.".into(),
                ));
                ctx.request_repaint();
                return;
            };
            if tx.send(EventMsg::List(items.clone())).is_err() {
                return;
            }
            ctx.request_repaint();
            std::thread::scope(|scope| {
                for n in 0..4 {
                    let (tx, items, ctx) = (&tx, &items, &ctx);
                    scope.spawn(move || {
                        for i in (n..items.len()).step_by(4) {
                            if let Some((path, _)) = items[i].1.split_once('\n') {
                                if path.bytes().all(|b| b.is_ascii_alphanumeric() || b == 47) {
                                    if let Some(im) = picture(path) {
                                        if tx.send(EventMsg::Picture(i, im)).is_err() {
                                            break;
                                        }
                                        ctx.request_repaint();
                                    }
                                }
                            }
                        }
                    });
                }
            });
        });
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let file = root().join("workshop.json");
        if !self.started {
            self.started = true;
            self.saved = std::fs::read(file.clone())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            self.load(ui.ctx().clone(), 1)
        }
        if let Some(rx) = &self.rx {
            for event in rx.try_iter() {
                match event {
                    EventMsg::Error(e) => self.message = e,
                    EventMsg::List(list) => {
                        self.message = if list.is_empty() {
                            "Нет результатов или формат страницы изменился".into()
                        } else {
                            String::new()
                        };
                        self.cards = list
                            .into_iter()
                            .map(|(id, title)| Card {
                                id,
                                title,
                                image: None,
                            })
                            .collect()
                    }
                    EventMsg::Picture(i, im) => {
                        self.cards[i].image = Some(ui.ctx().load_texture(
                            format!("steam{i}"),
                            im,
                            Default::default(),
                        ))
                    }
                }
            }
        }
        let mut apply = None;
        if let Some((id, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.pending = None;
                    self.notice.clear();
                    return Some(path);
                }
                Ok(Err(e)) => {
                    self.notice = format!("{id} · {e}");
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.notice = "Загрузка прервана".into();
                    self.pending = None;
                }
                _ => {}
            }
        }
        if !self.notice.is_empty() {
            ui.colored_label(MINT, &self.notice);
        }
        if let Some((id, _)) = &self.pending {
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{id} · Поиск и загрузка проекта…"));
                cancel = ui.button("Отменить применение").clicked();
            });
            if cancel {
                self.pending = None;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading("Мастерская Steam");
            let r = ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Название или Steam ID")
                    .desired_width(190.),
            );
            if primary(ui, "Найти") || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                self.load(ui.ctx().clone(), 1)
            }
            for (i, name) in ["Популярные", "Новые", "Топ", "Избранное", "С исходниками"]
                .iter()
                .enumerate()
            {
                if ui.selectable_value(&mut self.sort, i, *name).clicked() {
                    self.load(ui.ctx().clone(), 1)
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if self.sort < 3 && !sources::valid(self.query.trim()) {
                if ui
                    .add_enabled(self.page > 1, Button::new("Назад"))
                    .clicked()
                {
                    self.load(ui.ctx().clone(), self.page - 1)
                }
                ui.label(format!("{}", self.page));
                if ui
                    .add_enabled(!self.cards.is_empty(), Button::new("Далее"))
                    .clicked()
                {
                    self.load(ui.ctx().clone(), self.page + 1)
                }
            }
            ui.colored_label(
                SUB,
                "Обложка — статичная картинка. Для анимации выберите проект.",
            );
            ui.label(&self.message);
        });
        ui.separator();
        let cols = (ui.available_width() / 245.).floor().max(1.) as usize;
        ScrollArea::vertical()
            .id_salt((self.sort, self.page))
            .show(ui, |ui| {
                for row in self.cards.chunks(cols) {
                    ui.columns(cols, |columns| {
                        for (c, col) in row.iter().zip(columns) {
                            Frame::new()
                                .fill(PANEL)
                                .inner_margin(9)
                                .corner_radius(7)
                                .show(col, |ui| {
                                    let w = ui.available_width();
                                    let (rect, _) =
                                        ui.allocate_exact_size(vec2(w, 160.), Sense::hover());
                                    ui.painter().rect_filled(rect, 4., BG);
                                    if let Some(tex) = &c.image {
                                        Image::new(tex).paint_at(
                                            ui,
                                            Rect::from_center_size(
                                                rect.center(),
                                                tex.size_vec2()
                                                    * (160. / tex.size_vec2().y)
                                                        .min(w / tex.size_vec2().x),
                                            ),
                                        )
                                    }
                                    let name = c.title.split_once('\n').map(|s| s.1).unwrap_or("");
                                    ui.add_sized(
                                        [w, 25.],
                                        Label::new(RichText::new(name).strong()).truncate(),
                                    )
                                    .on_hover_text(name);
                                    ui.horizontal(|ui|{
 ui.hyperlink_to("Steam",format!("https://steamcommunity.com/sharedfiles/filedetails/?id={}",c.id));
 let pos=self.saved.iter().position(|x|x.0==c.id);
 if ui.selectable_label(pos.is_some(),if pos.is_some(){"Убрать"}else{"В избранное"}).clicked(){
 if let Some(p)=pos{self.saved.remove(p);}else{self.saved.push((c.id.clone(),c.title.clone()))}
 if let Err(e)=save(&file,&self.saved){self.message=e.to_string()}
 }
 });
                                    let local = sources::installed(&c.id);
                                    let installed = local.is_some();
                                    let mut preview = false;
                                    let mut browser=false;
                                    ui.horizontal_wrapped(|ui| {
                                        browser=ui.add_enabled(self.pending.is_none(),Button::new("VSTHEMES")).on_hover_text("Открыть во встроенном браузере. После скачивания ZIP проверим ID и применим проект.").clicked();
                                        ui.hyperlink_to(
                                            "GGNTW",
                                            format!("https://ggntw.com/steam/{}", c.id),
                                        );
                                    });
                                    if ui
                                        .add_enabled(
                                            self.pending.is_none(),
                                            Button::new("Применить обложку").min_size(vec2(w, 24.)),
                                        )
                                        .on_hover_text("Статичная картинка из Steam без анимации")
                                        .clicked()
                                    {
                                        preview = true;
                                    }
                                    ui.horizontal(|ui| {
                                        if let Some(repo) = sources::known(&c.id) {
                                            ui.hyperlink_to(
                                                "GitHub",
                                                format!("https://github.com/{repo}"),
                                            );
                                        }
                                        if ui.small_button("Из файла…").clicked() {
                                            apply = rfd::FileDialog::new()
                                                .add_filter(
                                                    "Проект или видео",
                                                    &[
                                                        "zip", "json", "mp4", "webm", "wmv", "mov",
                                                        "m4v",
                                                    ],
                                                )
                                                .pick_file();
                                            if apply.is_some() {
                                                self.pending = None;
                                            }
                                        }
                                    });
                                    let label = if installed {
                                        "Применить из Steam"
                                    } else if sources::known(&c.id).is_some() {
                                        "Скачать и применить"
                                    } else {
                                        "Найти проект и применить"
                                    };
                                    if ui
                                        .add_enabled(
                                            self.pending.is_none(),
                                            Button::new(label).min_size(vec2(w, 30.)),
                                        )
                                        .clicked()
                                        || preview || browser
                                    {
                                        if installed && !preview && !browser {
                                            apply = local
                                        } else {
                                            let (tx, rx) = mpsc::channel();
                                            let ctx = ui.ctx().clone();
                                            let id = c.id.clone();
                                            self.pending = Some((id.clone(), rx));
                                            self.notice.clear();
                                            std::thread::spawn(move || {
                                                let _ = tx.send(
                                                    (if browser{sources::browser(&id,true)}else if preview {
                                                        sources::cover(&id)
                                                    } else {
                                                        sources::download(&id)
                                                    })
                                                    .map_err(|e| e.to_string()),
                                                );
                                                ctx.request_repaint();
                                            });
                                        }
                                    }
                                });
                        }
                    });
                    ui.add_space(10.);
                }
            });
        apply
    }
}
#[test]
fn catalog_card() {
    let items = parse_catalog(
        r#"<a href="https://steamcommunity.com/sharedfiles/filedetails/?id=123"><img src="https://images.steamusercontent.com/ugc/123/ABC/?imw=322" alt="Sea &amp; Sky"/></a>"#,
    );
    assert_eq!(
        items,
        vec![("123".to_owned(), "123/ABC/\nSea & Sky".to_owned())]
    );
}
