//! One thread that keeps pictures, one save at a time: when saves pile up
//! only the newest is written, and closing waits for it.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Sender, channel},
    thread::JoinHandle,
};

pub use super::store::{Id, Store};
use crate::doc::Doc;

/// One save: the picture as it was, and which layer pixels changed.
pub struct Job {
    pub id: Id,
    pub doc: Doc,
    pub origin: Option<PathBuf>,
    pub versions: HashMap<u64, u64>,
}

pub struct Saver {
    tx: Sender<Job>,
    thread: JoinHandle<()>,
}

impl Saver {
    /// Start the saving thread; `failed` hears about saves that went wrong.
    pub fn start(store: Store, failed: impl Fn(String) + Send + 'static) -> Saver {
        let (tx, rx) = channel::<Job>();
        let thread = std::thread::spawn(move || {
            while let Ok(mut job) = rx.recv() {
                // Saves that piled up meanwhile: only the newest counts.
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                if let Err(e) =
                    store.save_with(&job.id, &job.doc, job.origin.as_deref(), &job.versions)
                {
                    failed(e.to_string());
                }
            }
        });
        Saver { tx, thread }
    }

    pub fn send(&self, job: Job) {
        let _ = self.tx.send(job);
    }

    /// Wait for the last save to be written.
    pub fn finish(self) {
        drop(self.tx);
        let _ = self.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Doc, Layer, image::Image};

    fn job(store: &Store, id: &Id, layers: usize) -> Job {
        let mut d = Doc::new(8, 8);
        for _ in 1..layers {
            d.add_layer(Layer::raster("x", Image::new(8, 8)));
        }
        let _ = store;
        Job {
            id: id.clone(),
            doc: d,
            origin: None,
            versions: Default::default(),
        }
    }

    #[test]
    fn newest_wins_and_finish_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create(None);
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        for n in 1..=6 {
            saver.send(job(&store, &id, n));
        }
        saver.finish();
        assert_eq!(store.load(&id).unwrap().0.layers.len(), 6);
    }

    #[test]
    fn failures_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        let saver = Saver::start(store.clone(), move |e| {
            let _ = tx.send(e);
        });
        saver.send(Job {
            id: Id("../bad".into()),
            doc: Doc::new(2, 2),
            origin: None,
            versions: Default::default(),
        });
        saver.finish();
        assert!(rx.try_recv().is_ok());
    }
}
