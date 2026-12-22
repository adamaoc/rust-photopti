//! Slow work, kept off the window's thread. Results come back as messages.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use eframe::egui::{ColorImage, Context};

use crate::batch::{self, Batch, Progress, Summary};
use crate::discovery::{Found, Limits, find_images};
use crate::imaging::{self, Bitmap, ImageError, ImageInfo};

const READERS: usize = 4;

pub enum Message {
    Found(Found),
    Info(PathBuf, Result<ImageInfo, ImageError>),
    Thumbnail(PathBuf, Option<ColorImage>),
    /// A larger picture for the crop editor.
    Preview(PathBuf, Option<ColorImage>),
    Progress(Progress),
    Finished(Result<Summary, ImageError>),
}

enum Task {
    Info(PathBuf),
    Thumbnail(PathBuf, u32),
}

#[derive(Default)]
struct Queue {
    thumbnails: VecDeque<Task>,
    infos: VecDeque<Task>,
}

pub struct Workers {
    context: Context,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    running: Option<Running>,
}

struct Running {
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Workers {
    pub fn new(context: Context) -> Self {
        let (sender, receiver) = channel();
        let workers = Workers { context, sender, receiver, queue: Arc::default(), running: None };
        for reader in 0..READERS {
            let queue = Arc::clone(&workers.queue);
            let reply = workers.replier();
            std::thread::spawn(move || {
                loop {
                    let result = match next_task(&queue, reader == 0) {
                        Task::Info(path) => {
                            let info = imaging::read_info(&path);
                            Message::Info(path, info)
                        }
                        Task::Thumbnail(path, side) => {
                            let picture = imaging::read_preview(&path, side).ok().map(to_picture);
                            Message::Thumbnail(path, picture)
                        }
                    };
                    if !reply(result) {
                        return;
                    }
                }
            });
        }
        workers
    }

    /// Sends a message and wakes the window. Returns false once it has closed.
    fn replier(&self) -> impl Fn(Message) -> bool + Send + Sync + use<> {
        let sender = self.sender.clone();
        let context = self.context.clone();
        move |message| {
            let open = sender.send(message).is_ok();
            context.request_repaint();
            open
        }
    }

    pub fn receive(&self) -> Option<Message> {
        self.receiver.try_recv().ok()
    }

    pub fn find(&self, inputs: Vec<PathBuf>, output_name: String) {
        let reply = self.replier();
        std::thread::spawn(move || {
            reply(Message::Found(find_images(&inputs, &output_name, Limits::default())))
        });
    }

    pub fn read_infos(&self, photos: impl Iterator<Item = PathBuf>) {
        let (queue, wake) = &*self.queue;
        lock(queue).infos.extend(photos.map(Task::Info));
        wake.notify_all();
    }

    /// Asks for these thumbnails next, dropping older requests not started yet.
    /// That way fast scrolling only loads what ends up on screen.
    pub fn want_thumbnails(&self, photos: Vec<PathBuf>, side: u32) -> Vec<PathBuf> {
        let (queue, wake) = &*self.queue;
        let mut queue = lock(queue);
        let dropped = queue
            .thumbnails
            .drain(..)
            .filter_map(|task| match task {
                Task::Thumbnail(path, _) => Some(path),
                Task::Info(_) => None,
            })
            .collect();
        queue.thumbnails.extend(photos.into_iter().map(|path| Task::Thumbnail(path, side)));
        wake.notify_all();
        dropped
    }

    pub fn forget_requests(&self) {
        *lock(&self.queue.0) = Queue::default();
    }

    pub fn read_preview(&self, photo: PathBuf, side: u32) {
        let reply = self.replier();
        std::thread::spawn(move || {
            let picture = imaging::read_preview(&photo, side).ok().map(to_picture);
            reply(Message::Preview(photo, picture))
        });
    }

    pub fn start(&mut self, batch: Batch) {
        let cancel = Arc::new(AtomicBool::new(false));
        let reply = self.replier();
        let stop = Arc::clone(&cancel);
        let thread = std::thread::spawn(move || {
            let result = batch::run(&batch, &stop, &|progress| {
                reply(Message::Progress(progress));
            });
            reply(Message::Finished(result));
        });
        self.running = Some(Running { cancel, thread });
    }

    pub fn cancel(&self) {
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn batch_finished(&mut self) {
        self.running = None;
    }

    /// Stops a batch and waits for photos in progress, so quitting never
    /// leaves a half-written file.
    pub fn shut_down(&mut self) {
        self.cancel();
        if let Some(running) = self.running.take() {
            let _ = running.thread.join();
        }
    }
}

fn lock(queue: &Mutex<Queue>) -> std::sync::MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One reader does photo sizes first. They are quick, and until they are known
/// the gallery's rows keep changing.
fn next_task((queue, wake): &(Mutex<Queue>, Condvar), sizes_first: bool) -> Task {
    let mut queue = lock(queue);
    loop {
        let next = if sizes_first {
            queue.infos.pop_front().or_else(|| queue.thumbnails.pop_front())
        } else {
            queue.thumbnails.pop_front().or_else(|| queue.infos.pop_front())
        };
        if let Some(task) = next {
            return task;
        }
        queue = wake.wait(queue).unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

fn to_picture(bitmap: Bitmap) -> ColorImage {
    let size = [bitmap.width as usize, bitmap.height as usize];
    ColorImage::from_rgba_premultiplied(size, &bitmap.pixels)
}
