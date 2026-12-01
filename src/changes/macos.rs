use super::*;
use std::time::Duration;
#[derive(Default)]
pub struct NativeSource {
    stream: Option<dutop_macos_events::Client>,
    root: Option<RootStamp>,
    executable: Option<PathBuf>,
}
impl NativeSource {
    pub fn with_executable(executable: PathBuf) -> Self {
        Self {
            executable: Some(executable),
            ..Self::default()
        }
    }
}
impl ChangeSource for NativeSource {
    fn start(&mut self, root: &RootStamp, previous: &[VolumeCursor]) -> io::Result<()> {
        self.stop();
        if previous.len() > 1 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let previous = previous.first().map(|c| dutop_macos_events::Cursor {
            volume_identity: c.volume_identity.clone(),
            event_id: c.event_id,
        });
        self.stream = Some(dutop_macos_events::Client::start(
            &self
                .executable
                .clone()
                .map_or_else(std::env::current_exe, Ok)?,
            &root.path,
            previous.as_ref(),
        )?);
        self.root = Some(root.clone());
        Ok(())
    }
    fn checkpoint(&mut self, cancelled: &AtomicBool) -> io::Result<ChangeBatch> {
        let batch = self
            .stream
            .as_mut()
            .ok_or_else(|| io::Error::other("event stream not started"))?
            .checkpoint(cancelled, Duration::from_secs(2))?;
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| io::Error::other("missing event root"))?;
        if RootStamp::read(&root.path)? != *root {
            return Ok(ChangeBatch {
                coverage: Coverage::FullScanRequired(RescanReason::RootChanged),
                ..ChangeBatch::empty(vec![])
            });
        }
        Ok(normalize(
            root,
            batch
                .events
                .into_iter()
                .map(|e| RawChange {
                    path: e.relative,
                    flags: e.flags,
                })
                .collect(),
            vec![VolumeCursor {
                volume_identity: batch.cursor.volume_identity,
                event_id: batch.cursor.event_id,
            }],
            batch.lost,
            batch.outside_hardlink,
            batch.mount_changed,
        ))
    }
    fn stop(&mut self) {
        self.stream.take();
        self.root.take();
    }
}
