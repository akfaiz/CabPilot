//! The shared region: header, seqlock protocol, writer and reader.
//!
//! Layout: eight 64-bit header words, [`FRAME_WORDS`] payload words, then the
//! [`TelemetryDetails`] block with a seqlock word of its own in front.
//! **Every** shared word is an atomic, so concurrent access from two processes
//! has no data race. A seqlock makes the multi-word payload coherent:
//!
//! * The single writer makes the counter odd, writes the payload, then makes
//!   it even again with release ordering.
//! * A reader loads the counter (acquire), copies the payload, and accepts the
//!   copy only if the counter is even and unchanged afterwards.
//!
//! The writer never waits for a reader. If a reader keeps losing the race it
//! gets `None` and tries again on its next poll; the game is never blocked.

use core::marker::PhantomData;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::details::{DETAILS_WORDS, TelemetryDetails};
use crate::frame::{FRAME_WORDS, TelemetryFrame};

/// First header word: the ASCII string `CABPILOT`. Written last during
/// initialization (release) so a reader that sees it sees a complete header.
pub const MAGIC: u64 = u64::from_le_bytes(*b"CABPILOT");

/// Incompatible layout changes bump the major version.
pub const VERSION_MAJOR: u16 = 1;
/// Compatible additions bump the minor version.
pub const VERSION_MINOR: u16 = 0;

pub const HEADER_WORDS: usize = 8;
pub const HEADER_SIZE: usize = HEADER_WORDS * 8;
/// The details' seqlock word, right after the frame.
const DETAILS_SEQLOCK: usize = HEADER_WORDS + FRAME_WORDS;
/// Total bytes of the region: header, payload and details.
pub const REGION_SIZE: usize = (DETAILS_SEQLOCK + 1 + DETAILS_WORDS) * 8;

/// Maximum attempts for one [`FrameReader::read`] before giving up.
const READ_ATTEMPTS: usize = 128;

#[repr(C)]
#[derive(Debug)]
struct Header {
    magic: AtomicU64,
    /// `major << 48 | minor << 32 | byte_size`.
    layout: AtomicU64,
    /// Changes whenever a publisher (re)initializes the region.
    generation: AtomicU64,
    /// Seqlock counter: odd while a publish is in progress.
    seqlock: AtomicU64,
    /// Number of frames published since initialization.
    frame_sequence: AtomicU64,
    /// Publisher wall-clock milliseconds at the last publish (diagnostics).
    heartbeat_ms: AtomicU64,
    /// Which channel groups the publisher registered successfully.
    capabilities: AtomicU64,
    /// `payload_offset << 32 | payload_words`.
    payload: AtomicU64,
}

const _: () = assert!(size_of::<Header>() == HEADER_SIZE);

/// Why a region was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionError {
    /// Not initialized (yet) or not a CabPilot region.
    BadMagic,
    IncompatibleMajor {
        found: u16,
    },
    /// The region is smaller than the layout it claims.
    TooSmall {
        byte_size: u32,
    },
    /// The payload description is not the one this build understands.
    UnsupportedPayload,
    /// The memory handed to [`Region::from_raw`] is misaligned or too short.
    BadMemory,
}

/// Borrowed view over the shared memory.
#[derive(Clone, Copy, Debug)]
pub struct Region<'a> {
    base: NonNull<AtomicU64>,
    _backing: PhantomData<&'a AtomicU64>,
}

impl<'a> Region<'a> {
    /// # Safety
    ///
    /// `base` must point to at least `len` bytes that stay mapped for `'a`,
    /// and any other party that writes the region must do so only through
    /// atomic accesses of this layout. `len` and alignment are validated.
    pub unsafe fn from_raw(base: *mut u8, len: usize) -> Result<Self, RegionError> {
        if base.is_null() || len < REGION_SIZE || !(base as usize).is_multiple_of(8) {
            return Err(RegionError::BadMemory);
        }
        Ok(Self {
            // SAFETY: checked non-null above.
            base: unsafe { NonNull::new_unchecked(base.cast::<AtomicU64>()) },
            _backing: PhantomData,
        })
    }

    fn header(&self) -> &'a Header {
        // SAFETY: `from_raw` guaranteed at least `REGION_SIZE` bytes at 8-byte
        // alignment, and `Header` is a `repr(C)` array of atomics.
        unsafe { &*self.base.as_ptr().cast::<Header>() }
    }

    fn payload(&self) -> &'a [AtomicU64] {
        // SAFETY: the payload follows the header inside the validated length.
        unsafe { core::slice::from_raw_parts(self.base.as_ptr().add(HEADER_WORDS), FRAME_WORDS) }
    }

    /// Odd while the details are being written; 0 while there are none.
    fn details_seqlock(&self) -> &'a AtomicU64 {
        // SAFETY: the word is inside the validated length.
        unsafe { &*self.base.as_ptr().add(DETAILS_SEQLOCK) }
    }

    fn details(&self) -> &'a [AtomicU64] {
        // SAFETY: the details end exactly at the validated length.
        unsafe {
            core::slice::from_raw_parts(self.base.as_ptr().add(DETAILS_SEQLOCK + 1), DETAILS_WORDS)
        }
    }
}

/// Heap-backed region for tests and in-process use.
#[derive(Debug)]
pub struct HeapRegion {
    words: Box<[AtomicU64]>,
}

impl HeapRegion {
    pub fn new() -> Self {
        let words = (0..REGION_SIZE / 8).map(|_| AtomicU64::new(0)).collect();
        Self { words }
    }
}

impl Default for HeapRegion {
    fn default() -> Self {
        Self::new()
    }
}

/// Something that owns memory laid out as a region.
pub trait RegionBacking {
    fn region(&self) -> Region<'_>;
}

impl RegionBacking for HeapRegion {
    fn region(&self) -> Region<'_> {
        // SAFETY: the boxed slice is `REGION_SIZE` bytes, 8-byte aligned (it is
        // a slice of `AtomicU64`) and lives as long as `self`.
        unsafe { Region::from_raw(self.words.as_ptr() as *mut u8, REGION_SIZE) }
            .expect("heap region has the exact size and alignment")
    }
}

impl<B: RegionBacking + ?Sized> RegionBacking for std::sync::Arc<B> {
    fn region(&self) -> Region<'_> {
        (**self).region()
    }
}

/// Header facts a reader learned from a valid region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionInfo {
    pub version_major: u16,
    pub version_minor: u16,
    pub byte_size: u32,
    pub generation: u64,
    pub capabilities: u64,
}

fn read_info(header: &Header) -> Result<RegionInfo, RegionError> {
    if header.magic.load(Ordering::Acquire) != MAGIC {
        return Err(RegionError::BadMagic);
    }
    let layout = header.layout.load(Ordering::Relaxed);
    let version_major = (layout >> 48) as u16;
    let version_minor = (layout >> 32) as u16;
    let byte_size = layout as u32;
    if version_major != VERSION_MAJOR {
        return Err(RegionError::IncompatibleMajor {
            found: version_major,
        });
    }
    if (byte_size as usize) < REGION_SIZE {
        return Err(RegionError::TooSmall { byte_size });
    }
    let payload = header.payload.load(Ordering::Relaxed);
    if payload != ((HEADER_SIZE as u64) << 32 | FRAME_WORDS as u64) {
        return Err(RegionError::UnsupportedPayload);
    }
    Ok(RegionInfo {
        version_major,
        version_minor,
        byte_size,
        generation: header.generation.load(Ordering::Relaxed),
        capabilities: header.capabilities.load(Ordering::Relaxed),
    })
}

/// The single publisher. Exactly one writer may exist per region.
#[derive(Debug)]
pub struct FrameWriter<B: RegionBacking> {
    backing: B,
    /// Seqlock counter value; kept locally because only the writer changes it.
    seqlock: u64,
    frames: u64,
    details_seqlock: u64,
}

impl<B: RegionBacking> FrameWriter<B> {
    /// Initialize (or re-initialize after a publisher restart) the region.
    ///
    /// Readers see the magic cleared while the header is rewritten, then a new
    /// `generation`, and treat that as "publisher restarted".
    pub fn initialize(backing: B, generation: u64, capabilities: u64) -> Self {
        let header = backing.region().header();
        header.magic.store(0, Ordering::Release);
        header.layout.store(
            (VERSION_MAJOR as u64) << 48 | (VERSION_MINOR as u64) << 32 | REGION_SIZE as u64,
            Ordering::Relaxed,
        );
        header.generation.store(generation, Ordering::Relaxed);
        header.seqlock.store(0, Ordering::Relaxed);
        header.frame_sequence.store(0, Ordering::Relaxed);
        header.heartbeat_ms.store(0, Ordering::Relaxed);
        header.capabilities.store(capabilities, Ordering::Relaxed);
        header.payload.store(
            (HEADER_SIZE as u64) << 32 | FRAME_WORDS as u64,
            Ordering::Relaxed,
        );
        let region = backing.region();
        region.details_seqlock().store(0, Ordering::Relaxed);
        for word in region.payload().iter().chain(region.details()) {
            word.store(0, Ordering::Relaxed);
        }
        header.magic.store(MAGIC, Ordering::Release);
        Self {
            backing,
            seqlock: 0,
            frames: 0,
            details_seqlock: 0,
        }
    }

    /// Publish one frame. Never blocks and never waits for readers.
    pub fn publish(&mut self, frame: &TelemetryFrame, heartbeat_ms: u64) {
        let region = self.backing.region();
        let header = region.header();
        let words = frame.to_words();

        self.seqlock = self.seqlock.wrapping_add(1); // odd: write in progress
        header.seqlock.store(self.seqlock, Ordering::Relaxed);
        fence(Ordering::Release);

        for (slot, word) in region.payload().iter().zip(words) {
            slot.store(word, Ordering::Relaxed);
        }
        self.frames += 1;
        header.frame_sequence.store(self.frames, Ordering::Relaxed);
        header.heartbeat_ms.store(heartbeat_ms, Ordering::Relaxed);

        self.seqlock = self.seqlock.wrapping_add(1); // even: coherent again
        header.seqlock.store(self.seqlock, Ordering::Release);
    }

    /// Publish the details; call it when they change, not every frame.
    pub fn publish_details(&mut self, details: &TelemetryDetails) {
        let region = self.backing.region();
        let seqlock = region.details_seqlock();

        self.details_seqlock = self.details_seqlock.wrapping_add(1);
        seqlock.store(self.details_seqlock, Ordering::Relaxed);
        fence(Ordering::Release);

        for (slot, bytes) in region
            .details()
            .iter()
            .zip(details.as_bytes().as_chunks::<8>().0)
        {
            slot.store(u64::from_ne_bytes(*bytes), Ordering::Relaxed);
        }

        self.details_seqlock = self.details_seqlock.wrapping_add(1);
        seqlock.store(self.details_seqlock, Ordering::Release);
    }

    pub fn backing(&self) -> &B {
        &self.backing
    }
}

/// One coherent copy of the latest frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub frame: TelemetryFrame,
    /// Frames published since the publisher initialized the region.
    pub sequence: u64,
    pub heartbeat_ms: u64,
    pub generation: u64,
}

/// A consumer of the region. Many readers may exist; none can block the writer.
#[derive(Debug)]
pub struct FrameReader<B: RegionBacking> {
    backing: B,
}

impl<B: RegionBacking> FrameReader<B> {
    /// Validate the header and attach. Fails while the publisher has not
    /// initialized the region or if the layout is incompatible.
    pub fn open(backing: B) -> Result<Self, RegionError> {
        read_info(backing.region().header())?;
        Ok(Self { backing })
    }

    /// Current header facts; errors if the publisher is mid-restart.
    pub fn info(&self) -> Result<RegionInfo, RegionError> {
        read_info(self.backing.region().header())
    }

    /// Copy the latest frame, or `None` if nothing was published yet, the
    /// publisher is restarting, or the read kept losing the race.
    pub fn read(&self) -> Option<Snapshot> {
        let region = self.backing.region();
        let header = region.header();
        if header.magic.load(Ordering::Acquire) != MAGIC {
            return None;
        }
        for _ in 0..READ_ATTEMPTS {
            let before = header.seqlock.load(Ordering::Acquire);
            if before & 1 == 1 {
                core::hint::spin_loop();
                continue;
            }
            let mut words = [0u64; FRAME_WORDS];
            for (word, slot) in words.iter_mut().zip(region.payload()) {
                *word = slot.load(Ordering::Relaxed);
            }
            let sequence = header.frame_sequence.load(Ordering::Relaxed);
            let heartbeat_ms = header.heartbeat_ms.load(Ordering::Relaxed);
            let generation = header.generation.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if header.seqlock.load(Ordering::Relaxed) != before {
                continue;
            }
            if sequence == 0 {
                return None;
            }
            return Some(Snapshot {
                frame: TelemetryFrame::from_words(&words),
                sequence,
                heartbeat_ms,
                generation,
            });
        }
        None
    }

    /// Changes when the details do; 0 while none were published. Cheap, so a
    /// poller can tell whether [`Self::details`] is worth calling.
    pub fn details_revision(&self) -> u64 {
        let region = self.backing.region();
        if region.header().magic.load(Ordering::Acquire) != MAGIC {
            return 0;
        }
        region.details_seqlock().load(Ordering::Acquire)
    }

    /// Copy the latest details and their revision, or `None` if there are none
    /// or the read kept losing the race.
    pub fn details(&self) -> Option<(u64, Box<TelemetryDetails>)> {
        let region = self.backing.region();
        if region.header().magic.load(Ordering::Acquire) != MAGIC {
            return None;
        }
        let seqlock = region.details_seqlock();
        let mut words = vec![0u64; DETAILS_WORDS];
        for _ in 0..READ_ATTEMPTS {
            let before = seqlock.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before & 1 == 1 {
                core::hint::spin_loop();
                continue;
            }
            for (word, slot) in words.iter_mut().zip(region.details()) {
                *word = slot.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if seqlock.load(Ordering::Relaxed) == before {
                return Some((before, TelemetryDetails::from_words(&words)));
            }
        }
        None
    }

    pub fn backing(&self) -> &B {
        &self.backing
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::frame::valid;

    fn frame_for(n: u64) -> TelemetryFrame {
        // Every field derives from `n`, so a torn read is detectable.
        TelemetryFrame {
            valid: n,
            flags: n,
            game_state: n as u32,
            game_kind: n as u32,
            game_version: n as u32,
            telemetry_version: n as u32,
            render_time_us: n,
            simulation_time_us: n,
            paused_simulation_time_us: n,
            position_x: n as f64,
            position_y: n as f64,
            position_z: n as f64,
            heading_turns: 0.0,
            pitch_turns: 0.0,
            roll_turns: 0.0,
            speed_mps: 0.0,
            engine_rpm: 0.0,
            engine_gear: 0,
            steering: 0.0,
            throttle: 0.0,
            brake: 0.0,
            clutch: 0.0,
            cruise_control_mps: 0.0,
            fuel_liters: 0.0,
            odometer_km: 0.0,
            nav_distance_m: 0.0,
            nav_time_s: 0.0,
            nav_speed_limit_mps: 0.0,
            fuel_capacity_liters: 0.0,
            fuel_range_km: 0.0,
            rest_stop_minutes: 0,
            reserved: 0,
            job: [n; 4],
            ..TelemetryFrame::default()
        }
    }

    fn is_coherent(frame: &TelemetryFrame, n: u64) -> bool {
        *frame == frame_for(n)
    }

    #[test]
    fn region_layout_constants() {
        assert_eq!(HEADER_SIZE, 64);
        assert_eq!(REGION_SIZE, 64 + 1056 + 8 + DETAILS_WORDS * 8);
        assert_eq!(&MAGIC.to_le_bytes(), b"CABPILOT");
    }

    #[test]
    fn unwritten_region_is_rejected() {
        let backing = HeapRegion::new();
        assert_eq!(
            FrameReader::open(&backing).unwrap_err(),
            RegionError::BadMagic
        );
    }

    #[test]
    fn nothing_published_reads_none() {
        let backing = Arc::new(HeapRegion::new());
        let _writer = FrameWriter::initialize(Arc::clone(&backing), 7, 0);
        let reader = FrameReader::open(backing).unwrap();
        assert_eq!(reader.read(), None);
        assert_eq!(reader.info().unwrap().generation, 7);
    }

    #[test]
    fn publish_then_read_round_trips() {
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, valid::SPEED);
        let reader = FrameReader::open(backing).unwrap();

        let frame = TelemetryFrame {
            valid: valid::SPEED,
            speed_mps: 25.0,
            ..TelemetryFrame::default()
        };
        writer.publish(&frame, 1_000);
        let snapshot = reader.read().expect("a frame was published");
        assert_eq!(snapshot.frame, frame);
        assert_eq!(snapshot.sequence, 1);
        assert_eq!(snapshot.heartbeat_ms, 1_000);
        assert_eq!(snapshot.generation, 1);
        assert_eq!(reader.info().unwrap().capabilities, valid::SPEED);
    }

    #[test]
    fn restart_changes_generation_and_resets_sequence() {
        let backing = Arc::new(HeapRegion::new());
        let mut first = FrameWriter::initialize(Arc::clone(&backing), 1, 0);
        first.publish(&frame_for(5), 1);
        let reader = FrameReader::open(Arc::clone(&backing)).unwrap();
        assert_eq!(reader.read().unwrap().sequence, 1);

        let mut second = FrameWriter::initialize(Arc::clone(&backing), 2, 0);
        assert_eq!(
            reader.read(),
            None,
            "no frame until the new publisher publishes"
        );
        second.publish(&frame_for(9), 2);
        let snapshot = reader.read().unwrap();
        assert_eq!(snapshot.generation, 2);
        assert_eq!(snapshot.sequence, 1);
        assert!(is_coherent(&snapshot.frame, 9));
    }

    #[test]
    fn details_are_read_whole_and_only_after_a_publish() {
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, 0);
        let reader = FrameReader::open(backing).unwrap();
        assert_eq!(reader.details_revision(), 0);
        assert!(reader.details().is_none());

        let mut details = TelemetryDetails::default();
        details.truck.set_text(0, "scania");
        details.events[9].set_number(0, 3.0);
        writer.publish_details(&details);

        let (revision, read) = reader.details().expect("published");
        assert_eq!(revision, reader.details_revision());
        assert_eq!(*read, details);
        assert_eq!(reader.read(), None, "details are not a frame");
    }

    #[test]
    fn incompatible_major_is_rejected() {
        let backing = HeapRegion::new();
        let _writer = FrameWriter::initialize(&backing, 1, 0);
        // Corrupt the version word the way a future layout would.
        backing.words[1].store(
            (VERSION_MAJOR as u64 + 1) << 48 | REGION_SIZE as u64,
            Ordering::Relaxed,
        );
        assert_eq!(
            FrameReader::open(&backing).unwrap_err(),
            RegionError::IncompatibleMajor {
                found: VERSION_MAJOR + 1
            }
        );
    }

    #[test]
    fn from_raw_rejects_short_or_misaligned_memory() {
        let words = vec![0u64; REGION_SIZE / 8];
        let base = words.as_ptr() as *mut u8;
        // SAFETY: the pointer is valid; the function only validates and returns.
        assert!(matches!(
            unsafe { Region::from_raw(base, REGION_SIZE - 8) },
            Err(RegionError::BadMemory)
        ));
        assert!(matches!(
            unsafe { Region::from_raw(base.wrapping_add(1), REGION_SIZE) },
            Err(RegionError::BadMemory)
        ));
    }

    impl RegionBacking for &HeapRegion {
        fn region(&self) -> Region<'_> {
            (**self).region()
        }
    }

    /// One writer and several readers hammering the region: every successful
    /// read must be a coherent frame, and sequence numbers must never go back.
    #[test]
    fn concurrent_reads_are_never_torn() {
        const PUBLISHES: u64 = 200_000;
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 1, 0);
        let done = Arc::new(AtomicBool::new(false));

        let readers: Vec<_> = (0..3)
            .map(|_| {
                let reader = FrameReader::open(Arc::clone(&backing)).unwrap();
                let done = Arc::clone(&done);
                std::thread::spawn(move || {
                    let (mut reads, mut last_sequence) = (0u64, 0u64);
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !done.load(Ordering::Acquire) && Instant::now() < deadline {
                        if let Some(snapshot) = reader.read() {
                            assert!(
                                is_coherent(&snapshot.frame, snapshot.frame.valid),
                                "torn frame: {snapshot:?}"
                            );
                            assert_eq!(
                                snapshot.frame.valid, snapshot.sequence,
                                "frame and sequence must belong together"
                            );
                            assert!(
                                snapshot.sequence >= last_sequence,
                                "sequence went backwards"
                            );
                            last_sequence = snapshot.sequence;
                            reads += 1;
                        }
                    }
                    reads
                })
            })
            .collect();

        for n in 1..=PUBLISHES {
            writer.publish(&frame_for(n), n);
        }
        done.store(true, Ordering::Release);

        let total: u64 = readers
            .into_iter()
            .map(|reader| reader.join().unwrap())
            .sum();
        assert!(total > 0, "readers should have observed some frames");
    }
}
