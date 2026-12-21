//! Recording format, recorder, replayer and summary for telemetry sessions.
//!
//! A recording (`.cabrec`) stores every frame the plugin published, with its
//! time offset, so a drive captured once can feed the service and tests
//! without the game running. The format is documented in
//! `docs/protocol/recording-format.md`.

#[cfg(target_endian = "big")]
compile_error!("the recording format is little-endian and only little-endian hosts are supported");

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use telemetry_ipc::channels::{Channels, Int};
use telemetry_ipc::frame::{FRAME_WORDS, valid};
use telemetry_ipc::{FrameReader, FrameWriter, RegionBacking, TelemetryFrame};

pub const MAGIC: [u8; 8] = *b"CABREC01";
pub const FORMAT_VERSION: u32 = 1;
pub const HEADER_SIZE: usize = 40;
pub const RECORD_SIZE: usize = 16 + TelemetryFrame::SIZE;

#[derive(Debug)]
pub enum RecordingError {
    Io(io::Error),
    BadMagic,
    UnsupportedVersion(u32),
    FrameSizeMismatch {
        found: u32,
    },
    /// The file ends inside a record, for example after a crash while writing.
    Truncated,
}

impl std::fmt::Display for RecordingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::BadMagic => write!(f, "not a CabPilot recording"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported recording version {version}")
            }
            Self::FrameSizeMismatch { found } => write!(
                f,
                "frame size {found} does not match this build ({}); the recording was made with a different protocol",
                TelemetryFrame::SIZE
            ),
            Self::Truncated => write!(f, "the recording ends in the middle of a record"),
        }
    }
}

impl std::error::Error for RecordingError {}

impl From<io::Error> for RecordingError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingHeader {
    pub ipc_major: u16,
    pub ipc_minor: u16,
    pub capabilities: u64,
    pub created_unix_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    /// Microseconds since the first recorded frame (recorder's monotonic clock).
    pub elapsed_us: u64,
    /// The publisher's frame sequence number, so gaps stay visible.
    pub sequence: u64,
    pub frame: TelemetryFrame,
}

#[derive(Debug)]
pub struct RecordingWriter<W: Write> {
    out: W,
}

impl<W: Write> RecordingWriter<W> {
    pub fn new(mut out: W, header: &RecordingHeader) -> io::Result<Self> {
        let mut bytes = [0u8; HEADER_SIZE];
        bytes[0..8].copy_from_slice(&MAGIC);
        bytes[8..12].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes[12..16].copy_from_slice(&(TelemetryFrame::SIZE as u32).to_le_bytes());
        bytes[16..18].copy_from_slice(&header.ipc_major.to_le_bytes());
        bytes[18..20].copy_from_slice(&header.ipc_minor.to_le_bytes());
        // bytes[20..24] reserved, zero.
        bytes[24..32].copy_from_slice(&header.capabilities.to_le_bytes());
        bytes[32..40].copy_from_slice(&header.created_unix_ms.to_le_bytes());
        out.write_all(&bytes)?;
        Ok(Self { out })
    }

    pub fn append(&mut self, record: &Record) -> io::Result<()> {
        let mut bytes = [0u8; RECORD_SIZE];
        bytes[0..8].copy_from_slice(&record.elapsed_us.to_le_bytes());
        bytes[8..16].copy_from_slice(&record.sequence.to_le_bytes());
        for (index, word) in record.frame.to_words().iter().enumerate() {
            let start = 16 + index * 8;
            bytes[start..start + 8].copy_from_slice(&word.to_le_bytes());
        }
        self.out.write_all(&bytes)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.out.flush()?;
        Ok(self.out)
    }
}

#[derive(Debug)]
pub struct RecordingReader<R: Read> {
    input: R,
    header: RecordingHeader,
}

impl<R: Read> RecordingReader<R> {
    pub fn new(mut input: R) -> Result<Self, RecordingError> {
        let mut bytes = [0u8; HEADER_SIZE];
        input
            .read_exact(&mut bytes)
            .map_err(|error| match error.kind() {
                io::ErrorKind::UnexpectedEof => RecordingError::BadMagic,
                _ => RecordingError::Io(error),
            })?;
        if bytes[0..8] != MAGIC {
            return Err(RecordingError::BadMagic);
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != FORMAT_VERSION {
            return Err(RecordingError::UnsupportedVersion(version));
        }
        let frame_size = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        if frame_size as usize != TelemetryFrame::SIZE {
            return Err(RecordingError::FrameSizeMismatch { found: frame_size });
        }
        Ok(Self {
            input,
            header: RecordingHeader {
                ipc_major: u16::from_le_bytes(bytes[16..18].try_into().unwrap()),
                ipc_minor: u16::from_le_bytes(bytes[18..20].try_into().unwrap()),
                capabilities: u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
                created_unix_ms: u64::from_le_bytes(bytes[32..40].try_into().unwrap()),
            },
        })
    }

    pub fn header(&self) -> &RecordingHeader {
        &self.header
    }

    /// `Ok(None)` at a clean end of file, `Err(Truncated)` inside a record.
    pub fn next_record(&mut self) -> Result<Option<Record>, RecordingError> {
        let mut bytes = [0u8; RECORD_SIZE];
        let mut filled = 0;
        while filled < RECORD_SIZE {
            let read = self.input.read(&mut bytes[filled..])?;
            if read == 0 {
                return if filled == 0 {
                    Ok(None)
                } else {
                    Err(RecordingError::Truncated)
                };
            }
            filled += read;
        }
        let mut words = [0u64; FRAME_WORDS];
        for (index, word) in words.iter_mut().enumerate() {
            let start = 16 + index * 8;
            *word = u64::from_le_bytes(bytes[start..start + 8].try_into().unwrap());
        }
        Ok(Some(Record {
            elapsed_us: u64::from_le_bytes(bytes[0..8].try_into().unwrap()),
            sequence: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            frame: TelemetryFrame::from_words(&words),
        }))
    }
}

impl<R: Read> Iterator for RecordingReader<R> {
    type Item = Result<Record, RecordingError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_record().transpose()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecordStats {
    pub frames: u64,
    /// Frames the publisher made that the recorder polled too slowly to see.
    pub missed: u64,
    /// Times the publisher restarted during the recording.
    pub restarts: u32,
    pub duration_us: u64,
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Copy every new frame from `reader` into `writer` until `stop` is set or
/// `limit` elapses after the first frame. `idle` is called between polls.
pub fn record<B: RegionBacking, W: Write>(
    reader: &FrameReader<B>,
    out: W,
    stop: &AtomicBool,
    limit: Option<Duration>,
    mut idle: impl FnMut(),
) -> Result<RecordStats, RecordingError> {
    let info = reader.info().map_err(|error| {
        RecordingError::Io(io::Error::other(format!(
            "shared memory not ready: {error:?}"
        )))
    })?;
    let mut writer = RecordingWriter::new(
        out,
        &RecordingHeader {
            ipc_major: info.version_major,
            ipc_minor: info.version_minor,
            capabilities: info.capabilities,
            created_unix_ms: unix_millis(),
        },
    )?;

    let mut stats = RecordStats::default();
    let (mut start, mut last_flush) = (None::<Instant>, Instant::now());
    let (mut last_sequence, mut last_generation) = (0u64, None::<u64>);

    while !stop.load(Ordering::Acquire) {
        if let Some(snapshot) = reader.read() {
            let restarted =
                last_generation.is_some_and(|generation| generation != snapshot.generation);
            if restarted {
                stats.restarts += 1;
            }
            if restarted || snapshot.sequence != last_sequence {
                if !restarted && last_generation.is_some() && snapshot.sequence > last_sequence + 1
                {
                    stats.missed += snapshot.sequence - last_sequence - 1;
                }
                let began = *start.get_or_insert_with(Instant::now);
                let elapsed = began.elapsed();
                writer.append(&Record {
                    elapsed_us: elapsed.as_micros() as u64,
                    sequence: snapshot.sequence,
                    frame: snapshot.frame,
                })?;
                stats.frames += 1;
                stats.duration_us = elapsed.as_micros() as u64;
                last_sequence = snapshot.sequence;
                last_generation = Some(snapshot.generation);
                if limit.is_some_and(|limit| elapsed >= limit) {
                    break;
                }
            }
        }
        if last_flush.elapsed() >= Duration::from_secs(1) {
            writer.flush()?;
            last_flush = Instant::now();
        }
        idle();
    }
    writer.finish()?;
    Ok(stats)
}

/// Publish recorded frames into `writer` with their original timing divided
/// by `speed`. `wait` receives how long to sleep before each frame.
pub fn replay<B: RegionBacking>(
    writer: &mut FrameWriter<B>,
    records: impl Iterator<Item = Result<Record, RecordingError>>,
    speed: f64,
    stop: &AtomicBool,
    mut wait: impl FnMut(Duration),
) -> Result<u64, RecordingError> {
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    };
    let start = Instant::now();
    let mut published = 0;
    for record in records {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let record = record?;
        let due = Duration::from_secs_f64(record.elapsed_us as f64 / 1_000_000.0 / speed);
        if let Some(remaining) = due.checked_sub(start.elapsed()) {
            wait(remaining);
        }
        writer.publish(&record.frame, unix_millis());
        published += 1;
    }
    Ok(published)
}

/// A deterministic, plausible drive for developing clients without the game.
///
/// Published at 60 frames per second: accelerate to about 70 km/h while
/// steering through a gentle left-hand curve, cruise, brake to a stop, then
/// pause for the last two seconds. Position follows the SDK convention
/// (heading counterclockwise from north; X east, Z south), so a client that
/// draws it correctly draws a smooth arc. Fuel is provided; navigation
/// channels are deliberately absent so clients exercise the "absent" path.
pub fn synthetic_drive(seconds: u32) -> (RecordingHeader, Vec<Record>) {
    use telemetry_ipc::frame::{game_kind, game_state};

    const FPS: u32 = 60;
    let seconds = seconds.max(10);
    let capabilities = valid::POSE
        | valid::SPEED
        | valid::ENGINE_RPM
        | valid::ENGINE_GEAR
        | valid::THROTTLE
        | valid::BRAKE
        | valid::FUEL
        | valid::FUEL_CAPACITY
        | valid::FUEL_RANGE
        | valid::FUEL_WARNING
        | valid::REST_STOP;
    let header = RecordingHeader {
        ipc_major: telemetry_ipc::VERSION_MAJOR,
        ipc_minor: telemetry_ipc::VERSION_MINOR,
        capabilities,
        created_unix_ms: 0,
    };

    let dt = 1.0 / FPS as f64;
    let drive_seconds = (seconds - 2) as f64;
    let (mut x, mut z, mut heading) = (-58_400.0_f64, -105_060.0_f64, 0.654_f64);
    let mut records = Vec::with_capacity((seconds * FPS) as usize);

    for index in 0..seconds * FPS {
        let t = index as f64 * dt;
        let paused = t >= drive_seconds;
        let speed = if paused {
            0.0
        } else if t < 0.3 * drive_seconds {
            19.4 * (t / (0.3 * drive_seconds))
        } else if t < 0.75 * drive_seconds {
            19.4
        } else {
            19.4 * ((drive_seconds - t) / (0.25 * drive_seconds)).max(0.0)
        };

        // A gentle left-hand curve: heading increases (counterclockwise).
        heading = (heading + if paused { 0.0 } else { speed * dt * 0.0006 }).rem_euclid(1.0);
        let angle = std::f64::consts::TAU * heading;
        x += -angle.sin() * speed * dt; // north is -Z, west is -X
        z += -angle.cos() * speed * dt;

        let kmh = speed * 3.6;
        let gear = match kmh {
            k if k < 1.0 => 0,
            k if k < 15.0 => 4,
            k if k < 30.0 => 6,
            k if k < 50.0 => 8,
            _ => 10,
        };
        records.push(Record {
            elapsed_us: (index as u64 * 1_000_000) / FPS as u64,
            sequence: index as u64 + 1,
            frame: TelemetryFrame {
                valid: capabilities,
                game_state: if paused {
                    game_state::PAUSED
                } else {
                    game_state::DRIVING
                },
                game_kind: game_kind::ETS2,
                game_version: 22,
                telemetry_version: 0x0001_0001,
                render_time_us: (t * 1e6) as u64,
                simulation_time_us: (t * 1e6) as u64,
                paused_simulation_time_us: (t.min(drive_seconds) * 1e6) as u64,
                position_x: x,
                position_y: 32.0,
                position_z: z,
                heading_turns: heading as f32,
                speed_mps: speed as f32,
                engine_rpm: 600.0 + (kmh as f32 * 18.0).min(1_400.0),
                engine_gear: gear,
                throttle: if speed > 0.0 && t < 0.75 * drive_seconds {
                    0.4
                } else {
                    0.0
                },
                brake: if t >= 0.75 * drive_seconds && !paused {
                    0.5
                } else {
                    0.0
                },
                fuel_liters: 400.0 - (t as f32) * 0.01,
                fuel_capacity_liters: 600.0,
                fuel_range_km: 1200.0 - (t as f32) * 0.03,
                rest_stop_minutes: 320 - (t / 3.0) as i32,
                channels: {
                    let mut channels = Channels::default();
                    let minutes = 200 - (t / 3.0) as u32;
                    channels.set_int(Int::MandatoryBreakMinutes, Some(minutes));
                    channels
                },
                ..TelemetryFrame::default()
            },
        });
    }
    (header, records)
}

/// What a recording contains.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub frames: u64,
    pub duration_us: u64,
    /// Sequence numbers missing between consecutive records.
    pub gaps: u64,
    pub max_speed_kmh: f32,
    pub paused_frames: u64,
    pub driving_frames: u64,
    /// For each channel group, the number of frames where it was valid.
    pub coverage: Vec<(&'static str, u64)>,
    pub truncated: bool,
}

const COVERAGE_BITS: [(&str, u64); 18] = [
    ("pose", valid::POSE),
    ("speed", valid::SPEED),
    ("engine rpm", valid::ENGINE_RPM),
    ("engine gear", valid::ENGINE_GEAR),
    ("steering", valid::STEERING),
    ("throttle", valid::THROTTLE),
    ("brake", valid::BRAKE),
    ("clutch", valid::CLUTCH),
    ("cruise control", valid::CRUISE_CONTROL),
    ("fuel", valid::FUEL),
    ("odometer", valid::ODOMETER),
    ("navigation distance", valid::NAV_DISTANCE),
    ("navigation time", valid::NAV_TIME),
    ("navigation speed limit", valid::NAV_SPEED_LIMIT),
    ("fuel capacity", valid::FUEL_CAPACITY),
    ("fuel range", valid::FUEL_RANGE),
    ("fuel warning", valid::FUEL_WARNING),
    ("rest stop", valid::REST_STOP),
];

pub fn summarize<R: Read>(mut reader: RecordingReader<R>) -> Result<Summary, RecordingError> {
    use telemetry_ipc::frame::game_state;

    let mut summary = Summary {
        coverage: COVERAGE_BITS.iter().map(|(name, _)| (*name, 0)).collect(),
        ..Summary::default()
    };
    let mut last_sequence = None::<u64>;
    loop {
        match reader.next_record() {
            Ok(Some(record)) => {
                summary.frames += 1;
                summary.duration_us = record.elapsed_us;
                if let Some(last) = last_sequence
                    && record.sequence > last + 1
                {
                    summary.gaps += record.sequence - last - 1;
                }
                last_sequence = Some(record.sequence);
                match record.frame.game_state {
                    game_state::DRIVING => summary.driving_frames += 1,
                    game_state::PAUSED => summary.paused_frames += 1,
                    _ => {}
                }
                if record.frame.has(valid::SPEED) {
                    summary.max_speed_kmh = summary.max_speed_kmh.max(record.frame.speed_mps * 3.6);
                }
                for (slot, (_, bit)) in summary.coverage.iter_mut().zip(COVERAGE_BITS) {
                    if record.frame.has(bit) {
                        slot.1 += 1;
                    }
                }
            }
            Ok(None) => break,
            Err(RecordingError::Truncated) => {
                summary.truncated = true;
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use telemetry_ipc::HeapRegion;
    use telemetry_ipc::frame::game_state;

    use super::*;

    fn header() -> RecordingHeader {
        RecordingHeader {
            ipc_major: 0,
            ipc_minor: 2,
            capabilities: valid::SPEED | valid::POSE,
            created_unix_ms: 1_700_000_000_000,
        }
    }

    fn record_for(n: u64) -> Record {
        Record {
            elapsed_us: n * 16_667,
            sequence: n,
            frame: TelemetryFrame {
                valid: valid::SPEED,
                game_state: game_state::DRIVING,
                speed_mps: n as f32,
                position_x: n as f64 * 0.5,
                ..TelemetryFrame::default()
            },
        }
    }

    fn write_all(records: &[Record]) -> Vec<u8> {
        let mut writer = RecordingWriter::new(Vec::new(), &header()).unwrap();
        for record in records {
            writer.append(record).unwrap();
        }
        writer.finish().unwrap()
    }

    #[test]
    fn sizes_are_what_the_format_document_says() {
        assert_eq!(HEADER_SIZE, 40);
        assert_eq!(RECORD_SIZE, 1072);
        let bytes = write_all(&[record_for(1), record_for(2)]);
        assert_eq!(bytes.len(), 40 + 2 * 1072);
        assert_eq!(&bytes[0..8], b"CABREC01");
    }

    #[test]
    fn records_round_trip() {
        let originals: Vec<_> = (1..=5).map(record_for).collect();
        let bytes = write_all(&originals);
        let reader = RecordingReader::new(Cursor::new(bytes)).unwrap();
        assert_eq!(reader.header(), &header());
        let read: Vec<_> = reader.map(Result::unwrap).collect();
        assert_eq!(read, originals);
    }

    #[test]
    fn rejects_files_that_are_not_recordings() {
        for bytes in [b"hello".to_vec(), vec![0u8; 100], Vec::new()] {
            assert!(matches!(
                RecordingReader::new(Cursor::new(bytes)),
                Err(RecordingError::BadMagic)
            ));
        }
    }

    #[test]
    fn rejects_unknown_versions_and_frame_sizes() {
        let mut bytes = write_all(&[]);
        bytes[8] = 9;
        assert!(matches!(
            RecordingReader::new(Cursor::new(bytes)),
            Err(RecordingError::UnsupportedVersion(9))
        ));
        let mut bytes = write_all(&[]);
        bytes[12..16].copy_from_slice(&8u32.to_le_bytes());
        assert!(matches!(
            RecordingReader::new(Cursor::new(bytes)),
            Err(RecordingError::FrameSizeMismatch { found: 8 })
        ));
    }

    #[test]
    fn a_partial_last_record_is_reported_not_misread() {
        let mut bytes = write_all(&[record_for(1), record_for(2)]);
        bytes.truncate(bytes.len() - 7);
        let mut reader = RecordingReader::new(Cursor::new(bytes)).unwrap();
        assert!(reader.next_record().unwrap().is_some());
        assert!(matches!(
            reader.next_record(),
            Err(RecordingError::Truncated)
        ));
    }

    #[test]
    fn summary_counts_frames_gaps_and_coverage() {
        let mut records: Vec<_> = (1..=4).map(record_for).collect();
        records[3].sequence = 8; // 4 missing frames: 4, 5, 6, 7 are not recorded... 3 -> 8 skips 4 numbers
        records[3].frame.game_state = game_state::PAUSED;
        let summary =
            summarize(RecordingReader::new(Cursor::new(write_all(&records))).unwrap()).unwrap();
        assert_eq!(summary.frames, 4);
        assert_eq!(summary.gaps, 4);
        assert_eq!(summary.driving_frames, 3);
        assert_eq!(summary.paused_frames, 1);
        let speed = summary
            .coverage
            .iter()
            .find(|(name, _)| *name == "speed")
            .unwrap()
            .1;
        let rpm = summary
            .coverage
            .iter()
            .find(|(name, _)| *name == "engine rpm")
            .unwrap()
            .1;
        assert_eq!((speed, rpm), (4, 0));
        assert!((summary.max_speed_kmh - 4.0 * 3.6).abs() < 1e-3);
        assert!(!summary.truncated);
    }

    #[test]
    fn summary_marks_a_truncated_file() {
        let mut bytes = write_all(&[record_for(1), record_for(2)]);
        bytes.truncate(bytes.len() - 1);
        let summary = summarize(RecordingReader::new(Cursor::new(bytes)).unwrap()).unwrap();
        assert!(summary.truncated);
        assert_eq!(summary.frames, 1);
    }

    #[test]
    fn replay_publishes_every_frame_in_order_with_scaled_timing() {
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, 0);
        let reader = FrameReader::open(Arc::clone(&backing)).unwrap();
        let records: Vec<_> = (1..=4).map(record_for).collect();

        let mut waits = Vec::new();
        let stop = AtomicBool::new(false);
        let published = replay(
            &mut writer,
            records.iter().copied().map(Ok),
            2.0,
            &stop,
            |remaining| waits.push(remaining),
        )
        .unwrap();

        assert_eq!(published, 4);
        let last = reader.read().unwrap();
        assert_eq!(last.frame, records[3].frame);
        assert_eq!(last.sequence, 4);
        // At 2x speed the third frame is due at half its recorded offset.
        assert!(
            waits
                .iter()
                .all(|wait| *wait <= Duration::from_micros(4 * 16_667 / 2))
        );
    }

    #[test]
    fn replay_stops_when_asked() {
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, 0);
        let stop = AtomicBool::new(true);
        let published = replay(
            &mut writer,
            (1..=3).map(|n| Ok(record_for(n))),
            1.0,
            &stop,
            |_| {},
        )
        .unwrap();
        assert_eq!(published, 0);
    }

    #[test]
    fn replay_surfaces_a_corrupt_record() {
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(backing, 1, 0);
        let stop = AtomicBool::new(false);
        let records = vec![Ok(record_for(1)), Err(RecordingError::Truncated)];
        assert!(matches!(
            replay(&mut writer, records.into_iter(), 1.0, &stop, |_| {}),
            Err(RecordingError::Truncated)
        ));
    }

    #[test]
    fn recorder_captures_a_live_publisher_without_reordering() {
        let backing = Arc::new(HeapRegion::new());
        let mut publisher = FrameWriter::initialize(Arc::clone(&backing), 5, valid::SPEED);
        let reader = FrameReader::open(Arc::clone(&backing)).unwrap();
        let stop = Arc::new(AtomicBool::new(false));

        let thread_stop = Arc::clone(&stop);
        let feeder = std::thread::spawn(move || {
            for n in 1..=300u64 {
                publisher.publish(&record_for(n).frame, n);
                std::thread::sleep(Duration::from_micros(300));
            }
            std::thread::sleep(Duration::from_millis(30));
            thread_stop.store(true, Ordering::Release);
        });

        let mut out = Vec::new();
        let stats = record(&reader, &mut out, &stop, None, || {
            std::thread::sleep(Duration::from_micros(100));
        })
        .unwrap();
        feeder.join().unwrap();

        assert!(stats.frames > 0);
        let read: Vec<_> = RecordingReader::new(Cursor::new(out))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(read.len() as u64, stats.frames);
        assert!(
            read.windows(2)
                .all(|pair| pair[0].sequence < pair[1].sequence)
        );
        assert!(
            read.windows(2)
                .all(|pair| pair[0].elapsed_us <= pair[1].elapsed_us)
        );
        // Every recorded frame is exactly what the publisher made for that sequence.
        assert!(read.iter().all(|r| r.frame == record_for(r.sequence).frame));
        // The recorder accounts for frames it did not see.
        let last = read.last().unwrap();
        assert_eq!(
            stats.frames + stats.missed,
            last.sequence - read[0].sequence + 1
        );
    }

    #[test]
    fn synthetic_drive_is_deterministic_and_well_formed() {
        let (header, first) = synthetic_drive(20);
        let (_, second) = synthetic_drive(20);
        assert_eq!(first, second);
        assert_eq!(first.len(), 20 * 60);
        assert_eq!(first[0].sequence, 1);
        assert!(
            first
                .windows(2)
                .all(|pair| pair[1].sequence == pair[0].sequence + 1)
        );
        assert!(
            first
                .windows(2)
                .all(|pair| pair[1].elapsed_us > pair[0].elapsed_us)
        );
        assert_eq!(header.capabilities, first[0].frame.valid);
        let last = first.last().unwrap();
        assert_eq!(last.frame.game_state, game_state::PAUSED);
        assert_eq!(last.frame.speed_mps, 0.0);
        assert!(
            !first[0].frame.has(valid::NAV_DISTANCE),
            "navigation stays absent"
        );
    }

    #[test]
    fn synthetic_motion_follows_the_documented_heading_convention() {
        // Displacement direction must agree with the heading the frame reports:
        // heading counterclockwise from north, X east, Z south.
        let (_, records) = synthetic_drive(60);
        let mut checked = 0;
        for pair in records.windows(30) {
            let (a, b) = (&pair[0].frame, &pair[29].frame);
            let (dx, dz) = (b.position_x - a.position_x, b.position_z - a.position_z);
            if dx.hypot(dz) < 1.0 {
                continue;
            }
            let angle = std::f64::consts::TAU * f64::from(a.heading_turns);
            let expected = (-angle.sin(), -angle.cos());
            let travelled = (dx / dx.hypot(dz), dz / dx.hypot(dz));
            let dot = expected.0 * travelled.0 + expected.1 * travelled.1;
            assert!(
                dot > 0.99,
                "moving {travelled:?} but heading says {expected:?}"
            );
            checked += 1;
        }
        assert!(checked > 100);
    }

    #[test]
    fn synthetic_drive_summarizes_as_expected() {
        let (header, records) = synthetic_drive(30);
        let mut writer = RecordingWriter::new(Vec::new(), &header).unwrap();
        for record in &records {
            writer.append(record).unwrap();
        }
        let bytes = writer.finish().unwrap();
        let summary = summarize(RecordingReader::new(Cursor::new(bytes)).unwrap()).unwrap();
        assert_eq!(summary.frames, 30 * 60);
        assert_eq!(summary.gaps, 0);
        assert_eq!(summary.paused_frames, 2 * 60);
        assert!((summary.max_speed_kmh - 69.8).abs() < 0.5);
    }

    #[test]
    fn recorder_refuses_an_uninitialized_region() {
        let backing = Arc::new(HeapRegion::new());
        assert!(FrameReader::open(backing).is_err());
    }
}
