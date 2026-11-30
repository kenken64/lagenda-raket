use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}};

use eframe::egui::{self, Color32, ColorImage, RichText, TextureHandle, TextureOptions, Vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use serde::Deserialize;

const BG: Color32 = Color32::from_rgb(13, 16, 23);
const PANEL: Color32 = Color32::from_rgb(24, 29, 40);
const MUTED: Color32 = Color32::from_rgb(157, 169, 187);
const LIME: Color32 = Color32::from_rgb(193, 246, 105);
const PEOPLE_PAGE_SIZE: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Gender { Male, Female }

#[derive(Clone, Copy, PartialEq)]
enum Topic { Overview, Timeline, People, Legends, Competitions, Equipment, Brands }

impl Topic {
    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Timeline => "Year by year",
            Self::People => "People & photos",
            Self::Legends => "Legendary players",
            Self::Competitions => "Competitions",
            Self::Equipment => "Equipment & rules",
            Self::Brands => "Brands",
        }
    }
}

#[derive(Clone)]
struct Document { title: String, body: String }

#[derive(Clone, Deserialize)]
struct Person {
    name: String,
    qid: Option<String>,
    gender: Gender,
    description: String,
    image: Option<String>,
    source_url: Option<String>,
    artist: Option<String>,
    license: Option<String>,
    license_url: Option<String>,
    photo_note: Option<String>,
}

#[derive(Deserialize)]
struct PeopleManifest { people: Vec<Person> }

pub struct HistoryBrowser {
    root: Option<PathBuf>,
    error: Option<String>,
    topic: Topic,
    query: String,
    year_index: usize,
    person_index: Option<usize>,
    people_gender: Gender,
    people_page: usize,
    documents: Vec<Document>,
    years: Vec<(u16, Document)>,
    people: Vec<Person>,
    photos: HashMap<usize, TextureHandle>,
    failed_photos: HashSet<usize>,
    markdown_cache: CommonMarkCache,
}

fn find_history_root() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current.join("history"));
        candidates.push(current.join("../history"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(6) { candidates.push(ancestor.join("history")); }
    }
    candidates.into_iter().find(|path| path.join("README.md").is_file())
        .ok_or_else(|| "Could not find the history folder. Keep it beside ray-tracing-demo or run from the repository root.".to_string())
}

fn app_markdown(raw: &str) -> String {
    let mut result = String::new();
    let mut skip_start_here = false;
    for line in raw.lines() {
        if line == "## Start here" { skip_start_here = true; continue; }
        if skip_start_here {
            if line.starts_with("## ") { skip_start_here = false; } else { continue; }
        }
        if line.starts_with("[← ") { continue; }
        result.push_str(line);
        result.push('\n');
    }
    result
}

fn read_document(path: &Path) -> Result<Document, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let title = raw.lines().find_map(|line| line.strip_prefix("# ")).unwrap_or("Untitled").to_string();
    Ok(Document { title, body: app_markdown(&raw) })
}

impl HistoryBrowser {
    pub fn new() -> Self {
        let mut browser = Self {
            root: None, error: None, topic: Topic::Overview, query: String::new(),
            year_index: 0, person_index: None, people_gender: Gender::Male, people_page: 0,
            documents: Vec::new(), years: Vec::new(), people: Vec::new(),
            photos: HashMap::new(), failed_photos: HashSet::new(), markdown_cache: CommonMarkCache::default(),
        };
        let root = match find_history_root() {
            Ok(root) => root,
            Err(error) => { browser.error = Some(error); return browser; }
        };
        for filename in ["README.md", "legends.md", "competitions.md", "equipment.md", "brands.md"] {
            match read_document(&root.join(filename)) {
                Ok(document) => browser.documents.push(document),
                Err(error) => { browser.error = Some(error); return browser; }
            }
        }
        let years_dir = root.join("years");
        match fs::read_dir(&years_dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Some(year) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u16>().ok()) else { continue; };
                    match read_document(&path) {
                        Ok(document) => browser.years.push((year, document)),
                        Err(error) => { browser.error = Some(error); return browser; }
                    }
                }
                browser.years.sort_by_key(|(year, _)| *year);
            }
            Err(error) => { browser.error = Some(format!("{}: {error}", years_dir.display())); return browser; }
        }
        match fs::read_to_string(root.join("people.json")) {
            Ok(json) => match serde_json::from_str::<PeopleManifest>(&json) {
                Ok(manifest) => browser.people = manifest.people,
                Err(error) => browser.error = Some(format!("people.json: {error}")),
            },
            Err(error) => browser.error = Some(format!("people.json: {error}")),
        }
        browser.person_index = browser.people.iter().position(|person| person.gender == Gender::Male && person.image.is_some());
        browser.root = Some(root);
        browser
    }

    pub fn verify() -> Result<String, String> {
        let browser = Self::new();
        if let Some(error) = browser.error { return Err(error); }
        if browser.years.len() < 50 || browser.people.len() < 60 { return Err("History index is incomplete".into()); }
        let root = browser.root.as_ref().unwrap();
        let mut photo_count = 0;
        for person in &browser.people {
            if let Some(relative) = &person.image {
                let path = root.join(relative);
                let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                image::load_from_memory(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                if person.source_url.as_deref().unwrap_or("").is_empty() || person.license.as_deref().unwrap_or("").is_empty() {
                    return Err(format!("{} lacks photo attribution", person.name));
                }
                photo_count += 1;
            }
        }
        let male_count = browser.people.iter().filter(|person| person.gender == Gender::Male).count();
        let female_count = browser.people.len() - male_count;
        Ok(format!("{} year files, {} people ({} male, {} female), {} sourced portraits",
            browser.years.len(), browser.people.len(), male_count, female_count, photo_count))
    }

    fn ensure_photo(&mut self, ctx: &egui::Context, index: usize) -> Option<TextureHandle> {
        if let Some(texture) = self.photos.get(&index) { return Some(texture.clone()); }
        if self.failed_photos.contains(&index) { return None; }
        let Some(relative) = self.people[index].image.as_ref() else { return None; };
        let Some(root) = self.root.as_ref() else { return None; };
        let loaded = fs::read(root.join(relative)).ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|image| image.to_rgba8());
        if let Some(image) = loaded {
            let color = ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
            let texture = ctx.load_texture(format!("history-person-{index}"), color, TextureOptions::LINEAR);
            self.photos.insert(index, texture.clone());
            Some(texture)
        } else {
            self.failed_photos.insert(index);
            None
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("HISTORY LIBRARY").size(12.0).strong().color(LIME));
        ui.label(RichText::new("Origins to 2026").size(12.0).color(MUTED));
        ui.add_space(15.0);
        for topic in [Topic::Overview, Topic::Timeline, Topic::People, Topic::Legends, Topic::Competitions, Topic::Equipment, Topic::Brands] {
            if ui.selectable_label(self.topic == topic, topic.label()).clicked() { self.topic = topic; }
        }
        if self.topic == Topic::Timeline || self.topic == Topic::People {
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(10.0);
            let search = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(if self.topic == Topic::Timeline { "Search year or event" } else { "Search this tab" }));
            if search.changed() && self.topic == Topic::People { self.people_page = 0; }
        }
        if self.topic == Topic::Timeline {
            ui.add_space(10.0);
            egui::ScrollArea::vertical().id_salt("year-list").max_height(ui.available_height()).show(ui, |ui| {
                let needle = self.query.to_lowercase();
                for (index, (year, document)) in self.years.iter().enumerate() {
                    if !needle.is_empty() && !year.to_string().contains(&needle) && !document.body.to_lowercase().contains(&needle) { continue; }
                    let title = document.title.split_once('—').map(|(_, title)| title.trim()).unwrap_or(&document.title);
                    if ui.selectable_label(self.year_index == index, format!("{year}  {title}")).clicked() { self.year_index = index; }
                }
            });
        } else if self.topic == Topic::People {
            let count = self.people.iter().filter(|person| person.image.is_some()).count();
            ui.add_space(10.0);
            ui.label(RichText::new(format!("{count} photos / {} people", self.people.len())).size(11.0).color(MUTED));
        }
    }

    fn document_view(&mut self, ui: &mut egui::Ui, index: usize) {
        if let Some(document) = self.documents.get(index) {
            let body = document.body.clone();
            CommonMarkViewer::new().show(ui, &mut self.markdown_cache, &body);
        }
    }

    fn timeline_view(&mut self, ui: &mut egui::Ui) {
        if self.years.is_empty() { ui.label("No year files found."); return; }
        ui.label(RichText::new("YEAR BY YEAR").size(12.0).strong().color(LIME));
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} documented milestones, from {} to {}", self.years.len(), self.years.first().unwrap().0, self.years.last().unwrap().0)).size(13.0).color(MUTED));
        ui.add_space(17.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(self.year_index > 0, egui::Button::new("← Previous")).clicked() { self.year_index -= 1; }
            ui.label(RichText::new(format!("{} / {}", self.year_index + 1, self.years.len())).color(MUTED));
            if ui.add_enabled(self.year_index + 1 < self.years.len(), egui::Button::new("Next →")).clicked() { self.year_index += 1; }
        });
        ui.add_space(16.0);
        let (year, document) = &self.years[self.year_index];
        let lower = document.body.to_lowercase();
        let related: Vec<usize> = self.people.iter().enumerate()
            .filter(|(_, person)| lower.contains(&person.name.to_lowercase())
                || (*year == 2016 && person.name == "Carolina Marín" && lower.contains("marín")))
            .map(|(index, _)| index).take(4).collect();
        if !related.is_empty() {
            ui.label(RichText::new("PEOPLE IN THIS MILESTONE").size(11.0).strong().color(LIME));
            ui.add_space(8.0);
            let ctx = ui.ctx().clone();
            ui.horizontal_wrapped(|ui| {
                for &index in &related {
                    ui.allocate_ui(Vec2::new(238.0, 236.0), |ui| self.person_card(ui, &ctx, index));
                }
            });
            ui.add_space(16.0);
        }
        let body = self.years[self.year_index].1.body.clone();
        CommonMarkViewer::new().show(ui, &mut self.markdown_cache, &body);
    }

    fn person_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, index: usize) {
        let person = self.people[index].clone();
        let texture = self.ensure_photo(ctx, index);
        let width = ui.available_width().min(260.0).max(130.0);
        egui::Frame::new().fill(PANEL).corner_radius(12).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_min_width(width);
            ui.set_min_height(224.0);
            ui.vertical_centered(|ui| {
                if let Some(texture) = texture {
                    let [w, h] = texture.size();
                    let scale = (width / w as f32).min(150.0 / h as f32);
                    ui.add(egui::Image::new((texture.id(), Vec2::new(w as f32 * scale, h as f32 * scale))));
                    ui.add_space((150.0 - h as f32 * scale).max(0.0));
                } else {
                    ui.add_sized([width, 150.0], egui::Label::new(RichText::new("PHOTO\nUNAVAILABLE").size(12.0).strong().color(MUTED)));
                }
                ui.add_space(5.0);
                if ui.selectable_label(self.person_index == Some(index), RichText::new(&person.name).strong().color(Color32::WHITE)).clicked() {
                    if self.topic != Topic::People {
                        self.query.clear();
                        self.people_gender = person.gender;
                        self.people_page = self.people[..index].iter().filter(|candidate| candidate.gender == person.gender).count() / PEOPLE_PAGE_SIZE;
                    }
                    self.person_index = Some(index);
                    self.topic = Topic::People;
                }
                ui.label(RichText::new(if person.image.is_some() { "View credit & source" } else { "No verified portrait" }).size(10.0).color(MUTED));
            });
        });
    }

    fn people_pagination(&mut self, ui: &mut egui::Ui, total: usize) {
        let page_count = total.div_ceil(PEOPLE_PAGE_SIZE).max(1);
        self.people_page = self.people_page.min(page_count - 1);
        let start = self.people_page * PEOPLE_PAGE_SIZE;
        let end = (start + PEOPLE_PAGE_SIZE).min(total);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(if total == 0 { "0 results".to_string() } else {
                format!("Showing {}–{} of {total}", start + 1, end)
            }).size(12.0).color(MUTED));
            ui.add_space(16.0);
            if ui.add_enabled(self.people_page > 0, egui::Button::new("Previous")).clicked() { self.people_page -= 1; }
            for page in 0..page_count {
                if ui.selectable_label(self.people_page == page, (page + 1).to_string()).clicked() { self.people_page = page; }
            }
            if ui.add_enabled(self.people_page + 1 < page_count, egui::Button::new("Next")).clicked() { self.people_page += 1; }
        });
    }

    fn people_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let photo_count = self.people.iter().filter(|person| person.image.is_some()).count();
        ui.label(RichText::new("People who shaped badminton").size(25.0).strong().color(Color32::WHITE));
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} people from the history collection · {} sourced photos", self.people.len(), photo_count)).size(13.0).color(MUTED));
        ui.add_space(7.0);
        ui.label(RichText::new("Missing portraits are labelled clearly. Photos link to their Commons file page and license.").size(12.0).color(MUTED));
        ui.add_space(15.0);
        let male_count = self.people.iter().filter(|person| person.gender == Gender::Male).count();
        ui.horizontal(|ui| {
            if ui.selectable_label(self.people_gender == Gender::Male, format!("Male ({male_count})")).clicked() {
                self.people_gender = Gender::Male;
                self.people_page = 0;
                self.person_index = None;
            }
            if ui.selectable_label(self.people_gender == Gender::Female, format!("Female ({})", self.people.len() - male_count)).clicked() {
                self.people_gender = Gender::Female;
                self.people_page = 0;
                self.person_index = None;
            }
        });
        ui.add_space(12.0);
        let needle = self.query.to_lowercase();
        let matches: Vec<usize> = self.people.iter().enumerate()
            .filter(|(_, person)| person.gender == self.people_gender
                && (needle.is_empty() || person.name.to_lowercase().contains(&needle) || person.description.to_lowercase().contains(&needle)))
            .map(|(index, _)| index).collect();
        self.people_page = self.people_page.min(matches.len().div_ceil(PEOPLE_PAGE_SIZE).max(1) - 1);
        self.people_pagination(ui, matches.len());
        let start = self.people_page * PEOPLE_PAGE_SIZE;
        let visible = &matches[start..(start + PEOPLE_PAGE_SIZE).min(matches.len())];
        if visible.is_empty() { self.person_index = None; }
        else if !self.person_index.is_some_and(|index| visible.contains(&index)) { self.person_index = visible.first().copied(); }
        ui.add_space(18.0);
        if let Some(index) = self.person_index {
            let person = self.people[index].clone();
            let texture = self.ensure_photo(ctx, index);
            egui::Frame::new().fill(PANEL).corner_radius(12).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(texture) = texture {
                        let [w,h] = texture.size();
                        let scale = (150.0 / w as f32).min(200.0 / h as f32);
                        ui.add(egui::Image::new((texture.id(), Vec2::new(w as f32 * scale, h as f32 * scale))));
                        ui.add_space(16.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&person.name).size(23.0).strong().color(Color32::WHITE));
                        if !person.description.is_empty() { ui.label(RichText::new(&person.description).size(12.0).color(MUTED)); }
                        ui.add_space(8.0);
                        if let Some(url) = &person.source_url { ui.hyperlink_to("Photo source · Wikimedia Commons ↗", url); }
                        if let Some(artist) = &person.artist { ui.label(RichText::new(format!("Photo: {artist}")).size(11.0).color(MUTED)); }
                        if let Some(note) = &person.photo_note { ui.label(RichText::new(note).size(11.0).color(MUTED)); }
                        if let Some(license) = &person.license {
                            if let Some(url) = &person.license_url { ui.hyperlink_to(format!("License: {license} ↗"), url); }
                            else { ui.label(RichText::new(format!("License: {license}")).size(11.0).color(MUTED)); }
                        }
                        if person.image.is_none() { ui.label(RichText::new("No verified reusable portrait in this collection.").color(MUTED)); }
                        if let Some(qid) = &person.qid { ui.hyperlink_to("Person record ↗", format!("https://www.wikidata.org/wiki/{qid}")); }
                    });
                });
            });
            ui.add_space(20.0);
        }
        if matches.is_empty() { ui.label("No people match that search."); return; }
        for row in visible.chunks(3) {
            ui.columns(3, |columns| {
                for (slot, &index) in row.iter().enumerate() { self.person_card(&mut columns[slot], ctx, index); }
            });
            ui.add_space(10.0);
        }
        ui.add_space(8.0);
        self.people_pagination(ui, matches.len());
    }

    fn content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(error) = &self.error { ui.colored_label(Color32::from_rgb(255, 158, 137), error); return; }
        ui.style_mut().url_in_tooltip = true;
        egui::ScrollArea::both().id_salt("history-content").show(ui, |ui| {
            match self.topic {
                Topic::Overview => self.document_view(ui, 0),
                Topic::Timeline => self.timeline_view(ui),
                Topic::People => self.people_view(ui, ctx),
                Topic::Legends => {
                    if ui.button("Browse all people and photos →").clicked() { self.topic = Topic::People; }
                    ui.add_space(12.0);
                    self.document_view(ui, 1);
                }
                Topic::Competitions => self.document_view(ui, 2),
                Topic::Equipment => self.document_view(ui, 3),
                Topic::Brands => self.document_view(ui, 4),
            }
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("history-sidebar").resizable(false).exact_width(294.0)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(20)))
            .show(ctx, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(24)))
            .show(ctx, |ui| self.content(ui, ctx));
    }
}
