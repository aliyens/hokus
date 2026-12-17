use super::{
    event_tap::EngineState,
    hidutil::{recover_pending, Hidutil},
    top_row::Layout,
};
use crate::config::{trigger_keycode, Config};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

struct Request {
    config: Config,
    recording: bool,
    detect: bool,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub error: Option<String>,
    pub layout: Option<Layout>,
}

pub struct Keyboard {
    requests: mpsc::Sender<Option<Request>>,
    thread: Mutex<Option<JoinHandle<Result<(), String>>>>,
}

impl Keyboard {
    pub fn start(engine: Arc<EngineState>) -> std::io::Result<(Arc<Self>, mpsc::Receiver<Report>)> {
        let (requests, inbox) = mpsc::channel::<Option<Request>>();
        let (results, reports) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("hokus-keyboard".into())
            .spawn(move || {
                let mut hid = Hidutil::default();
                'worker: while let Ok(Some(mut request)) = inbox.recv() {
                    while let Ok(newer) = inbox.try_recv() {
                        let Some(mut newer) = newer else {
                            break 'worker;
                        };
                        newer.detect |= request.detect;
                        request = newer;
                    }
                    let Request {
                        mut config,
                        recording,
                        detect,
                    } = request;
                    let chord = config.modifiers.flags();
                    let inactive = recording || chord.is_empty();
                    config.suppress_native_behavior &= !inactive;
                    let error = hid.update(&config).err();
                    // The system write may have succeeded even if journal cleanup failed.
                    if hid.owns_caps() {
                        engine.configure(trigger_keycode("CapsLock"), chord);
                    } else if error.is_none()
                        || !config.enabled
                        || inactive
                        || config.trigger == "CapsLock"
                    {
                        let trigger = trigger_keycode(&config.trigger).filter(|_| {
                            config.enabled && !inactive && config.trigger != "CapsLock"
                        });
                        engine.configure(trigger, chord);
                    }
                    let layout = detect.then(Layout::detect);
                    if results.send(Report { error, layout }).is_err() {
                        break;
                    }
                }
                let result = recover_pending();
                engine.configure(None, Default::default());
                result
            })?;
        Ok((
            Arc::new(Self {
                requests,
                thread: Mutex::new(Some(thread)),
            }),
            reports,
        ))
    }

    pub fn submit(&self, config: Config, recording: bool, detect: bool) -> Result<(), String> {
        self.requests
            .send(Some(Request {
                config,
                recording,
                detect,
            }))
            .map_err(|_| "Keyboard worker stopped".into())
    }

    pub fn stop(&self) -> Result<(), String> {
        let mut guard = self.thread.lock().unwrap();
        if let Some(thread) = guard.take() {
            let _ = self.requests.send(None);
            thread.join().map_err(|_| "Keyboard worker failed")??;
        }
        Ok(())
    }
}

pub struct Shutdown(pub Arc<Keyboard>);

impl Drop for Shutdown {
    fn drop(&mut self) {
        if let Err(error) = self.0.stop() {
            eprintln!("Could not restore keyboard settings: {error}");
        }
    }
}
