use super::*;
#[derive(Default)]
pub struct NativeSource;
impl ChangeSource for NativeSource {
    fn start(&mut self, _: &RootStamp, _: &[VolumeCursor]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn checkpoint(&mut self, _: &AtomicBool) -> io::Result<ChangeBatch> {
        Ok(ChangeBatch {
            coverage: Coverage::FullScanRequired(RescanReason::Unsupported),
            ..ChangeBatch::empty(vec![])
        })
    }
    fn stop(&mut self) {}
}
