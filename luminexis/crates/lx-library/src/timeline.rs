use super::*;
/// Local calendar day, 30-minute session gap, one-second same-camera deck gap.
pub const SESSION_GAP_US: i64 = 30 * 60 * 1_000_000;
pub const BURST_GAP_US: i64 = 1_000_000;
#[derive(Clone, Debug)]
pub struct Frame {
    pub id: PhotoId,
    pub time: i64,
    pub offset_minutes: Option<i32>,
    pub camera: String,
    pub exposure: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: PhotoId,
    pub day: i64,
    pub session: PhotoId,
    pub burst: PhotoId,
    pub bracket: bool,
}
pub fn group_frames(mut frames: Vec<Frame>) -> Vec<Group> {
    frames.sort_by_key(|f| (f.time, f.id));
    let mut result: Vec<Group> = Vec::with_capacity(frames.len());
    let mut start = 0;
    let mut bracket = false;
    for (i, f) in frames.iter().enumerate() {
        let day = (f.time + i64::from(f.offset_minutes.unwrap_or(0)) * 60_000_000)
            .div_euclid(86_400_000_000);
        let previous = result.last();
        let session = previous
            .filter(|p| p.day == day && f.time - frames[i - 1].time <= SESSION_GAP_US)
            .map_or(f.id, |p| p.session);
        let burst = previous
            .filter(|p| {
                p.session == session
                    && !f.camera.is_empty()
                    && f.camera == frames[i - 1].camera
                    && f.time - frames[i - 1].time < BURST_GAP_US
            })
            .map_or(f.id, |p| p.burst);
        if previous.is_some_and(|p| p.burst != burst) {
            for g in &mut result[start..] {
                g.bracket = bracket;
            }
            start = i;
            bracket = false;
        }
        if i > start {
            if let (Some(a), Some(b)) = (frames[i - 1].exposure, f.exposure) {
                if a > 0. && b > 0. && (a / b).log2().abs() >= 0.3 {
                    bracket = true;
                }
            }
        }
        result.push(Group {
            id: f.id,
            day,
            session,
            burst,
            bracket: false,
        });
    }
    for g in &mut result[start..] {
        g.bracket = bracket;
    }
    result
}
impl Catalogue {
    pub fn regroup(&mut self) -> Result<Vec<Group>> {
        // The first operation in regroup_db is a read. Reserve the writer
        // before it so a concurrent thumbnail write cannot stale the snapshot.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let groups = regroup_db(&tx)?;
        tx.commit()?;
        Ok(groups)
    }
}
pub(crate) fn regroup_db(tx: &Connection) -> Result<Vec<Group>> {
    let frames = {
        let mut s=tx.prepare("SELECT id,capture_us,offset_minutes,camera,exposure FROM photos WHERE present=1 AND capture_us IS NOT NULL")?;
        let rows = s.query_map([], |r| {
            Ok(Frame {
                id: r.get(0)?,
                time: r.get(1)?,
                offset_minutes: r.get(2)?,
                camera: r.get(3)?,
                exposure: r.get(4)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let groups = group_frames(frames);
    tx.execute(
        "UPDATE photos SET day=NULL,session=NULL,burst=NULL,bracket=0",
        [],
    )?;
    {
        let mut s = tx.prepare("UPDATE photos SET day=?,session=?,burst=?,bracket=? WHERE id=?")?;
        for g in &groups {
            s.execute(params![g.day, g.session, g.burst, g.bracket, g.id])?;
        }
    }
    Ok(groups)
}

#[cfg(test)]
#[test]
fn regroup_waits_for_a_concurrent_catalogue_writer() {
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    // SQLite calls the busy handler for the reserved writer slot. A deferred
    // read-to-write upgrade can return SQLITE_BUSY without invoking it.
    static WAITING: Mutex<bool> = Mutex::new(false);
    static READER_WAITING: Condvar = Condvar::new();
    fn on_busy(_: i32) -> bool {
        *WAITING.lock().unwrap() = true;
        READER_WAITING.notify_one();
        std::thread::sleep(Duration::from_millis(1));
        true
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&root).unwrap();
    let scratch = tempfile::tempdir_in(root).unwrap();
    let mut reader = Catalogue::open(scratch.path()).unwrap();
    let mut writer = Catalogue::open(scratch.path()).unwrap();
    reader.db.busy_handler(Some(on_busy)).unwrap();
    let tx = writer.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    std::thread::scope(|scope| {
        let regroup = scope.spawn(move || reader.regroup());
        let deadline = std::time::Instant::now() + Duration::from_secs(480);
        let mut waiting = WAITING.lock().unwrap();
        while !*waiting && !regroup.is_finished() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            waiting = READER_WAITING.wait_timeout(waiting, left.min(Duration::from_millis(20))).unwrap().0;
        }
        let waited = *waiting;
        drop(waiting);
        tx.commit().unwrap();
        let groups = regroup.join().unwrap().unwrap();
        assert!(waited, "regroup must reserve the writer slot before reading");
        assert!(groups.is_empty());
    });
}

