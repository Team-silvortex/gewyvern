//! One outstanding publication per capture, including the one being processed.
//! The reader owns the open window; only a successful acknowledgement frees a slot.

use gewyvern::machine_error::{ErrorCategory, MachineError};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread;

type Result<T> = std::result::Result<T, MachineError>;

pub(super) struct Publisher<T> {
    send: SyncSender<T>,
    done: Receiver<Result<()>>,
    pending: bool,
}

fn disconnected() -> MachineError {
    MachineError::new(
        "capture_publisher_stopped",
        ErrorCategory::Internal,
        "capture publisher stopped without confirming its window",
        false,
        1,
    )
}

impl<T> Publisher<T> {
    pub(super) fn ready(&mut self) -> Result<bool> {
        if self.pending {
            match self.done.try_recv() {
                Ok(result) => {
                    self.pending = false;
                    result?;
                }
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => return Err(disconnected()),
            }
        }
        Ok(true)
    }

    pub(super) fn submit(&mut self, window: T) -> Result<()> {
        // The worker receiving a message is NOT a publication acknowledgement.
        if self.pending {
            return Err(MachineError::new(
                "capture_publisher_busy",
                ErrorCategory::Internal,
                "previous capture window has not been confirmed",
                false,
                1,
            ));
        }
        self.send.send(window).map_err(|_| disconnected())?;
        self.pending = true;
        Ok(())
    }

    fn finish(self) -> Result<()> {
        drop(self.send);
        if self.pending {
            self.done.recv().map_err(|_| disconnected())??;
        }
        Ok(())
    }
}

pub(super) fn run<T: Send>(
    mut publish: impl FnMut(T) -> Result<()> + Send,
    collect: impl FnOnce(&mut Publisher<T>) -> Result<()>,
) -> Result<()> {
    thread::scope(|scope| {
        let (send, receive) = sync_channel(1);
        let (ack, done) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("capture-publish".into())
            .spawn_scoped(scope, move || {
                for window in receive {
                    let result = publish(window);
                    let failed = result.is_err();
                    if ack.send(result).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|err| {
                MachineError::new(
                    "capture_publisher_start_failed",
                    ErrorCategory::Environment,
                    err.to_string(),
                    true,
                    1,
                )
            })?;
        let mut publisher = Publisher {
            send,
            done,
            pending: false,
        };
        let result = collect(&mut publisher);
        let published = publisher.finish();
        let joined = worker.join().map_err(|_| disconnected());
        match (result, published.and(joined)) {
            (Err(mut primary), Err(writer)) if primary != writer => {
                primary.message.push_str(&format!(
                    "; outstanding capture publication failed [{}]: {}",
                    writer.code, writer.message
                ));
                Err(primary)
            }
            (reader, writer) => reader.and(writer),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn await_ack<T>(writer: &mut Publisher<T>) -> Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        while !writer.ready()? {
            assert!(Instant::now() < deadline, "publisher never acknowledged");
            thread::yield_now();
        }
        Ok(())
    }

    #[test]
    fn receiving_a_window_does_not_free_the_slot() {
        let (entered, processing) = sync_channel(1);
        let (resume, gate) = sync_channel(1);
        let mut committed = Vec::new();
        let log = &mut committed;
        run(
            move |window| {
                if window == 1 {
                    entered.send(()).unwrap();
                    gate.recv_timeout(TIMEOUT).unwrap();
                }
                log.push(window);
                Ok(())
            },
            |writer| {
                assert!(writer.ready()?);
                writer.submit(1)?;
                processing.recv_timeout(TIMEOUT).unwrap();
                assert!(!writer.ready()?);
                assert_eq!(writer.submit(2).unwrap_err().code, "capture_publisher_busy");
                resume.send(()).unwrap();
                await_ack(writer)?;
                writer.submit(3)
            },
        )
        .unwrap();
        // The final window must have been acknowledged even without another poll.
        assert_eq!(committed, [1, 3]);
    }

    #[test]
    fn publication_failure_reaches_both_poll_and_shutdown() {
        let failure = MachineError::new(
            "output_write_failed",
            ErrorCategory::Io,
            "checkpoint failed",
            true,
            1,
        );
        for poll in [false, true] {
            let result = run(
                |()| Err(failure.clone()),
                |writer| {
                    writer.submit(())?;
                    if poll {
                        await_ack(writer)?;
                        panic!("publication error was not observed");
                    }
                    Ok(())
                },
            );
            assert_eq!(result, Err(failure.clone()));
        }
    }

    #[test]
    fn reader_failure_joins_the_writer_before_recovery() {
        let failure = MachineError::new(
            "capture_scope_removed",
            ErrorCategory::Environment,
            "removed",
            true,
            1,
        );
        let mut committed = None;
        let result = run(
            |v| {
                committed = Some(v);
                Ok(())
            },
            |writer| {
                writer.submit(7)?;
                Err(failure.clone())
            },
        );
        assert_eq!(result, Err(failure));
        assert_eq!(committed, Some(7));
    }

    #[test]
    fn simultaneous_failures_keep_the_reader_error_and_report_the_failed_write() {
        let reader = MachineError::new(
            "capture_scope_removed",
            ErrorCategory::Environment,
            "removed",
            true,
            1,
        );
        let failure = run(
            |()| {
                Err(MachineError::new(
                    "capture_status_write_failed",
                    ErrorCategory::Io,
                    "full",
                    false,
                    2,
                ))
            },
            |writer| {
                writer.submit(())?;
                Err(reader.clone())
            },
        )
        .unwrap_err();
        assert!(
            failure
                .message
                .contains("[capture_status_write_failed]: full")
        );
        assert_eq!(
            MachineError {
                message: reader.message.clone(),
                ..failure
            },
            reader
        );
    }

    #[test]
    fn a_worker_unwind_cannot_confirm_the_last_window() {
        let result = run(
            |()| panic!("injected publisher panic"),
            |writer| writer.submit(()),
        );
        assert_eq!(result, Err(disconnected()));
    }
}
