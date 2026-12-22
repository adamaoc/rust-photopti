//! The running app: connects the session, the background workers and the window.

pub mod colors;
pub mod finder;
mod pictures;
mod session;
mod workers;

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;

use eframe::egui::{Context, Ui};

pub(crate) use pictures::Pictures;
pub(crate) use session::{EditState, Session, describe_result};
use workers::Message;
pub(crate) use workers::Workers;

use crate::batch::{Progress, Summary};
use crate::discovery::EXTENSIONS;
use crate::settings::{Settings, SettingsFile};
use crate::ui::{self, View};

/// Things the user can ask for that need more than the session.
pub(crate) enum Action {
    PickPhotos,
    PickOutputFolder,
    Add(Vec<PathBuf>),
    Remove(PathBuf),
    Clear,
    Start,
    Cancel,
    ShowResults,
}

#[derive(Default)]
pub(crate) enum Run {
    #[default]
    Idle,
    Working {
        finished: usize,
        total: usize,
        cancelling: bool,
    },
    Done(Summary),
}

impl Run {
    pub fn is_working(&self) -> bool {
        matches!(self, Run::Working { .. })
    }
}

pub struct App {
    session: Session,
    pictures: Pictures,
    workers: Workers,
    run: Run,
    /// Photos the current or last batch finished, for the gallery's tick marks.
    finished: HashSet<PathBuf>,
    view: View,
    settings_file: SettingsFile,
    saved_settings: Settings,
    /// Sent by Finder, and added once no batch is running.
    waiting: Vec<PathBuf>,
}

impl App {
    pub fn new(context: &Context, settings_file: SettingsFile) -> Self {
        ui::theme::apply(context);
        let settings = settings_file.load();
        App {
            view: View::new(&settings),
            session: Session::new(settings.clone()),
            pictures: Pictures::default(),
            workers: Workers::new(context.clone()),
            run: Run::Idle,
            finished: HashSet::new(),
            settings_file,
            saved_settings: settings,
            waiting: Vec::new(),
        }
    }

    /// Adds files and folders, as if they had been dropped on the window.
    pub fn add(&mut self, inputs: Vec<PathBuf>) {
        if self.run.is_working() {
            self.session.status = "Wait for this batch to finish before adding photos.".into();
        } else if !inputs.is_empty() {
            self.workers.find(inputs, self.session.settings.output_name.trim().to_string());
        }
    }

    /// Adds photos sent by Finder. During a batch they wait for it to finish,
    /// because the user is in Finder and would miss a message saying no.
    pub fn open(&mut self, inputs: Vec<PathBuf>) {
        self.waiting.extend(inputs);
        if !self.run.is_working() {
            let inputs = std::mem::take(&mut self.waiting);
            self.add(inputs);
        }
    }

    fn receive(&mut self, context: &Context) {
        while let Some(message) = self.workers.receive() {
            match message {
                Message::Found(found) => {
                    let known = self.session.photos().len();
                    self.session.add(found);
                    let new = &self.session.photos()[known..];
                    if new.iter().any(|photo| ui::theme::needs_wide_font(photo)) {
                        ui::theme::add_wide_font(context);
                    }
                    self.workers.read_infos(new.iter().cloned());
                }
                Message::Info(photo, info) => self.pictures.set_info(photo, info.ok()),
                Message::Thumbnail(photo, picture) => {
                    self.pictures.set_thumbnail(context, photo, picture);
                }
                Message::Preview(photo, picture) => {
                    self.pictures.set_preview(context, &photo, picture);
                }
                Message::Progress(progress) => self.show_progress(progress),
                Message::Finished(result) => {
                    self.workers.batch_finished();
                    match result {
                        Ok(summary) => {
                            self.session.status = describe_result(&summary);
                            self.run = Run::Done(summary);
                        }
                        Err(error) => {
                            self.session.status = error.to_string();
                            self.run = Run::Idle;
                        }
                    }
                }
            }
        }
    }

    fn show_progress(&mut self, progress: Progress) {
        let Run::Working { finished: count, cancelling, .. } = &mut self.run else { return };
        match progress {
            Progress::Image { path, ok, finished, failed, total } => {
                *count = finished;
                if ok {
                    self.finished.insert(path);
                }
                if !*cancelling {
                    let failures =
                        if failed > 0 { format!(", {failed} failed") } else { String::new() };
                    self.session.status = format!("{finished} of {total}{failures}");
                }
            }
            Progress::CoverStarted => self.session.status = "Making the cover image…".into(),
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::PickPhotos => {
                let picked = rfd::FileDialog::new()
                    .set_title("Add photos or folders")
                    .add_filter("Photos", &EXTENSIONS)
                    .pick_files_or_folders();
                self.add(picked.unwrap_or_default());
            }
            Action::PickOutputFolder => {
                let picked = rfd::FileDialog::new()
                    .set_title("Choose where to save")
                    .set_can_create_directories(true)
                    .pick_folder();
                if let Some(folder) = picked {
                    self.session.choose_output_base(folder);
                }
            }
            Action::Add(inputs) => self.add(inputs),
            Action::Remove(photo) => {
                self.session.remove(&photo);
                self.pictures.forget(&photo);
                self.finished.remove(&photo);
                if self.session.photos().is_empty() {
                    self.clear();
                }
            }
            Action::Clear => self.clear(),
            Action::Start => self.start(),
            Action::Cancel => {
                if let Run::Working { cancelling, .. } = &mut self.run {
                    *cancelling = true;
                    self.session.status = "Finishing the photos in progress…".into();
                    self.workers.cancel();
                }
            }
            Action::ShowResults => {
                if let Run::Done(summary) = &self.run
                    && Command::new("/usr/bin/open").arg(&summary.output_dir).spawn().is_err()
                {
                    self.session.status = "Could not open the output folder.".into();
                }
            }
        }
    }

    fn clear(&mut self) {
        self.session.clear();
        self.workers.forget_requests();
        self.pictures = Pictures::default();
        self.finished.clear();
        self.run = Run::Idle;
    }

    fn start(&mut self) {
        if let Some(problem) = self.view.settings_problem() {
            self.session.status = problem;
            return;
        }
        match self.session.to_batch() {
            Ok(batch) => {
                self.finished.clear();
                self.session.status = "Starting…".into();
                self.run =
                    Run::Working { finished: 0, total: batch.images.len(), cancelling: false };
                self.workers.start(batch);
            }
            Err(problem) => self.session.status = problem,
        }
    }

    fn save_settings(&mut self) {
        if self.session.settings != self.saved_settings {
            self.saved_settings = self.session.settings.clone();
            if let Err(error) = self.settings_file.save(&self.saved_settings) {
                self.session.status = format!("Could not remember your settings: {error}");
            }
        }
    }
}

impl eframe::App for App {
    // Runs even when the window is covered, so a batch keeps reporting.
    fn logic(&mut self, context: &Context, _frame: &mut eframe::Frame) {
        self.receive(context);
        self.open(finder::take());
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        ui::place_window_buttons(ui, frame);
        let actions = self.view.show(
            ui,
            &mut self.session,
            &mut self.pictures,
            &self.workers,
            &self.run,
            &self.finished,
        );
        for action in actions {
            self.act(action);
        }
        // Waits for a slider to be let go, instead of writing on every step.
        if !ui.input(|input| input.pointer.any_down()) {
            self.save_settings();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.workers.shut_down();
        self.save_settings();
    }
}
