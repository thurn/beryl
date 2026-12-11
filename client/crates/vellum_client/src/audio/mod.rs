//! Sound (docs/vellum-3d.md, "Sound" and "Threads"): the effects the client lists in
//! `Frame::sounds` and the music it asks for with `Request::Music`, played as the web
//! interface's `ui/src/audio/sound.ts` plays them.
//!
//! The frame thread only sends messages. The audio thread owns the output device (`rodio`
//! over `cpal`, whose own callback thread mixes the samples) and every playing sound. At
//! startup a worker decodes every sound effect into memory, so that playing one never reads a
//! file; a music track is decoded on a worker when it is asked for, since the music decoded
//! whole would take about half a gigabyte. Stopping the audio thread waits for the decoding
//! workers it started, so no thread of this module outlives `Audio`.

pub mod device;
pub mod files;
pub mod handoff;
mod resume;
pub mod voices;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use app_screens::screens::Music;
use kit_frame::frame::Sound;
use rodio::source::UniformSourceIterator;
use rodio::{Player, Source};
use vellum_host::{Handle, spawn_named};

use device::{DefaultSink, Mixer, Sink};
use files::{Clip, Manifest};
use resume::{Early, resume_offset};
use voices::{Ask, Done};

/// How far each copy of a sound strays from the file, so that repeats are not identical: up to
/// this fraction in pitch and this many decibels in level, as in `sound.ts`.
const PITCH_JITTER: f32 = 0.03;
const GAIN_JITTER_DB: f32 = 1.0;
/// How much quieter the opponent's sounds play, in decibels (`Sound::theirs`).
const THEIRS_DB: f32 = -4.0;
/// How long one music track takes to fade into the next.
const CROSSFADE: Duration = Duration::from_millis(1500);
/// How long a sting (the win or the loss) takes to fade in: it starts at once.
const STING_FADE: Duration = Duration::from_millis(20);
/// How often the audio thread wakes with no message, to move fades on and change tracks.
const POLL: Duration = Duration::from_millis(50);

/// Where the audio thread plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The system's default output device.
    Device,
    /// Nowhere: the thread runs and decodes the effects, and drops every request to play. A run
    /// with no window uses this, so that agents' and checks' runs make no noise.
    Silent,
}

/// The audio thread, which plays what it is sent. Dropping it stops the thread.
pub struct Audio {
    sender: Sender<Message>,
    thread: Option<Handle<usize>>,
    /// Where the track playing is, which the audio thread updates as it plays.
    position: Arc<Mutex<Option<Position>>>,
}

/// Where in which track the music is: the music, the variant of its rotation, and how far
/// into that variant it has played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub music: Music,
    /// The index of the variant among the music's files.
    pub variant: usize,
    /// How far into the variant it has played.
    pub at: Duration,
}

/// The music the previous version of the library was playing when it handed over: where it
/// was, and when it was there, so that the time the swap took can be added to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resume {
    pub position: Position,
    pub taken: Instant,
}

enum Message {
    Play(Sound),
    Music(Option<Music>),
    /// Play this variant of this music from this point, the next time it starts.
    Resume(Resume),
    Levels(Levels),
    /// The worker has decoded the effects.
    Effects(Result<Vec<Vec<Clip>>, String>),
    /// A worker has decoded a track that `ticket` asked for.
    Track {
        ticket: u64,
        use_for: Use,
        variant: usize,
        clip: Result<Clip, String>,
    },
    Stop,
}

/// What a decoded track is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    /// To play now.
    Start,
    /// To follow the track playing, in a rotation.
    Next,
    /// To resume the music the previous version of the library was playing, decoded as soon
    /// as the handoff arrives rather than when the new version first asks for music.
    Resume,
}

/// The music's and the effects' levels as linear factors, 0 when muted. Each includes the
/// master level.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Levels {
    music: f32,
    effects: f32,
}

impl Levels {
    fn of(master: u8, music: u8, effects: u8, muted: bool) -> Self {
        let on = if muted { 0.0 } else { 1.0 };
        let master = f32::from(master.min(100)) / 100.0 * on;
        Self {
            music: f32::from(music.min(100)) / 100.0 * master,
            effects: f32::from(effects.min(100)) / 100.0 * master,
        }
    }
}

impl Audio {
    /// The audio thread at the levels `settings` give, or the defaults. A run with no window plays no sound
    /// (`silent`), so that agents' and checks' runs make none.
    pub fn start_with(silent: bool, settings: Option<&app_client::settings::Settings>) -> Self {
        let audio = Self::start(if silent {
            Output::Silent
        } else {
            Output::Device
        });
        let settings = settings.cloned().unwrap_or_default();
        audio.levels(
            settings.master,
            settings.music,
            settings.effects,
            settings.muted,
        );
        audio
    }

    /// Starts the audio thread at the web interface's default levels.
    #[must_use]
    pub fn start(output: Output) -> Self {
        match output {
            Output::Device => Self::start_with_opener(DefaultSink, None),
            Output::Silent => Self::spawn(None, None),
        }
    }

    /// Starts the audio thread with an opener called on that thread. If supplied, the decoded
    /// effects are available from the first cue, indexed by sound id and then variant.
    #[must_use]
    pub fn start_with_opener(opener: impl Sink, effects: Option<Vec<Vec<Clip>>>) -> Self {
        Self::spawn(Some(Box::new(opener)), effects)
    }

    fn spawn(opener: Option<Box<dyn Sink>>, effects: Option<Vec<Vec<Clip>>>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let position = Arc::new(Mutex::new(None));
        let thread = {
            let sender = sender.clone();
            let position = Arc::clone(&position);
            spawn_named("audio", move || {
                run(opener, effects, &sender, &receiver, position)
            })
        };
        Self {
            sender,
            thread: Some(thread),
            position,
        }
    }

    /// Where the track playing is, if one plays: what a new version of the library resumes
    /// the music from.
    #[must_use]
    pub fn position(&self) -> Option<Position> {
        *self
            .position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The next time `resume.position.music` starts, plays its variant from where it was at
    /// `resume.taken` plus the time since, rather than the next variant of its rotation from
    /// the beginning: the music the previous version of the library was playing, so that it
    /// plays on as if it had never stopped. The variant starts decoding at once.
    pub fn resume(&self, resume: Resume) {
        self.send(Message::Resume(resume));
    }

    /// Plays a sound effect.
    pub fn play(&self, sound: Sound) {
        self.send(Message::Play(sound));
    }

    /// Plays `music` from now on, or none.
    pub fn music(&self, music: Option<Music>) {
        self.send(Message::Music(music));
    }

    /// Sets the levels, from 0 to 100, or silence when `muted`. The master level scales the
    /// music and the effects.
    pub fn levels(&self, master: u8, music: u8, effects: u8, muted: bool) {
        self.send(Message::Levels(Levels::of(master, music, effects, muted)));
    }

    /// Stops the thread once it has handled every message sent before, and says how many
    /// requests to play it dropped for having no output.
    #[must_use]
    pub fn stop(mut self) -> usize {
        self.join()
    }

    fn send(&self, message: Message) {
        // The thread only ends when stopped, or panicked, which the join reports.
        let _ = self.sender.send(message);
    }

    fn join(&mut self) -> usize {
        self.send(Message::Stop);
        let Some(thread) = self.thread.take() else {
            return 0;
        };
        thread.join().unwrap_or_else(|_| {
            println!("vellum: the audio thread panicked");
            0
        })
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.join();
    }
}

/// The track playing.
struct Playing {
    player: Player,
    music: Music,
    variant: usize,
    clip: Clip,
    started: Instant,
    /// How far into the clip it started.
    offset: Duration,
    fade_in: Duration,
}

/// A track fading out, dropped once silent.
struct Fading {
    player: Player,
    from: f32,
    started: Instant,
}

/// One effect sent to the mixer. Dropping its source sets the same flag as stopping it.
struct EffectVoice {
    playing: voices::Playing,
    cue: usize,
    finished: Arc<AtomicBool>,
}

/// The audio thread's state.
struct Thread {
    manifest: Manifest,
    opener: Option<Box<dyn Sink>>,
    mixer: Option<Box<dyn Mixer>>,
    reported_unavailable: bool,
    sender: Sender<Message>,
    effects: Option<Vec<Vec<Clip>>>,
    /// How many copies of each sound play now, updated when a voice is added or reaped.
    copies: Vec<usize>,
    voices: Vec<EffectVoice>,
    next_voice: u64,
    levels: Levels,
    /// The music asked for last.
    wanted: Option<Music>,
    /// Raised by every change of music, so that a track still decoding when another is asked
    /// for never plays.
    ticket: u64,
    /// The variant of each music that plays next, as `MUSIC` orders them.
    rotation: [Option<usize>; files::MUSIC.len()],
    playing: Option<Playing>,
    /// The next variant of the looping track playing, decoded ahead, and its index.
    next: Option<(Clip, usize)>,
    fading: Vec<Fading>,
    /// Where to start the music the previous version of the library played (`Audio::resume`).
    resume: Option<Resume>,
    /// The variant `resume` names, decoding or decoded ahead of the first request for music.
    early: Option<Early>,
    /// Where the track playing is, for `Audio::position`.
    position: Arc<Mutex<Option<Position>>>,
    random: u64,
    dropped: usize,
    /// The decoding workers that may still run, joined when the thread stops.
    decoders: Vec<Handle<()>>,
}

/// The audio thread's body: handles messages until told to stop, and returns how many requests
/// to play it dropped for having no output.
fn run(
    opener: Option<Box<dyn Sink>>,
    effects: Option<Vec<Vec<Clip>>>,
    sender: &Sender<Message>,
    receiver: &Receiver<Message>,
    position: Arc<Mutex<Option<Position>>>,
) -> usize {
    let manifest = match Manifest::read() {
        Ok(manifest) => manifest,
        Err(error) => {
            println!("vellum: the app is silent: {error}");
            return drain(receiver);
        }
    };
    let mut decoders = Vec::new();
    if effects.is_none() {
        let manifest = manifest.clone();
        let sender = sender.clone();
        decoders.push(spawn_named("sound decoder", move || {
            let _ = sender.send(Message::Effects(files::decode_effects(&manifest)));
        }));
    }
    let mut thread = Thread {
        copies: vec![0; manifest.sounds.len()],
        voices: Vec::with_capacity(voices::LIMIT),
        next_voice: 0,
        manifest,
        opener,
        mixer: None,
        reported_unavailable: false,
        sender: sender.clone(),
        effects,
        levels: Levels::of(100, 35, 70, false),
        wanted: None,
        ticket: 0,
        rotation: [None; files::MUSIC.len()],
        playing: None,
        next: None,
        fading: Vec::new(),
        resume: None,
        early: None,
        position,
        random: seed(),
        dropped: 0,
        decoders,
    };
    loop {
        let message = match receiver.recv_timeout(POLL) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => {
                thread.poll();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match message {
            Message::Play(sound) => thread.play(sound),
            Message::Music(music) => thread.music(music),
            Message::Resume(resume) => thread.resume_from(resume),
            Message::Levels(levels) => {
                thread.levels = levels;
                thread.poll();
            }
            Message::Effects(Ok(effects)) => {
                eprintln!("vellum: {} sound effects decoded", effects.len());
                thread.effects = Some(effects);
            }
            Message::Effects(Err(error)) => {
                println!("vellum: the sound effects could not be decoded: {error}");
            }
            Message::Track {
                ticket,
                use_for,
                variant,
                clip,
            } => match clip {
                Err(error) => {
                    if use_for == Use::Resume {
                        thread.early_failed();
                    }
                    println!("vellum: a track could not be decoded: {error}");
                }
                Ok(clip) if use_for == Use::Resume => thread.early_decoded(clip, variant),
                Ok(_) if ticket != thread.ticket => {}
                Ok(clip) => match use_for {
                    Use::Start => thread.start(clip, variant),
                    Use::Next => thread.next = Some((clip, variant)),
                    Use::Resume => {}
                },
            },
            Message::Stop => break,
        }
    }
    // A worker sends to this thread's queue, which nobody reads from now on, and ends once it
    // has decoded what it was given.
    for decoder in thread.decoders.drain(..) {
        let _ = decoder.join();
    }
    thread.dropped
}

/// Counts the requests to play until told to stop, for a thread that has nothing to play
/// with.
fn drain(receiver: &Receiver<Message>) -> usize {
    let mut dropped = 0;
    while let Ok(message) = receiver.recv() {
        match message {
            Message::Play(_) | Message::Music(_) => dropped += 1,
            Message::Stop => break,
            _ => {}
        }
    }
    dropped
}

/// A seed for the variant and jitter choices, from the clock.
fn seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    nanos | 1
}

fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

impl Thread {
    /// A random number below `below`, from a xorshift generator.
    fn below(&mut self, below: usize) -> usize {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random % below.max(1) as u64) as usize
    }

    /// A random number between -1 and 1.
    fn jitter(&mut self) -> f32 {
        self.below(2001) as f32 / 1000.0 - 1.0
    }

    /// Plays an effect at varied pitch and level if it fits the copy and priority limits.
    fn play(&mut self, sound: Sound) {
        if self.open_output() {
            self.restart_music();
        }
        let Some(mixer) = &self.mixer else {
            self.dropped += 1;
            return;
        };
        let id = usize::from(sound.id.0);
        let Some(cue) = self.manifest.sounds.get(id).copied() else {
            return;
        };
        if self.effects.is_none() || self.levels.effects <= 0.0 {
            return;
        }
        let (channels, sample_rate) = mixer.format();
        self.reap_voices();
        if self.copies[id] >= cue.voices {
            return;
        }

        let ask = Ask {
            cue: sound.id,
            priority: cue.priority(sound.theirs),
        };
        let playing: Vec<_> = self.voices.iter().map(|voice| voice.playing).collect();
        let choice = voices::choose(&[ask], &playing);
        if choice.start.is_empty() {
            return;
        }

        let variant = self.below(cue.variants);
        let Some(buffer) = self
            .effects
            .as_ref()
            .and_then(|effects| effects.get(id)?.get(variant))
            .map(|clip| clip.buffer.clone())
        else {
            return;
        };
        let speed = 1.0 + self.jitter() * PITCH_JITTER;
        let theirs = if sound.theirs { THEIRS_DB } else { 0.0 };
        let gain = from_db(cue.gain + theirs + self.jitter() * GAIN_JITTER_DB);
        let input = buffer.speed(speed).amplify(self.levels.effects * gain);
        // Convert before wrapping so the mixer's resampler cannot play buffered samples
        // after the stop flag is set.
        let input = UniformSourceIterator::new(input, channels, sample_rate);

        if !choice.stop.is_empty() {
            for voice in &self.voices {
                if choice.stop.contains(&voice.playing.id) {
                    voice.finished.store(true, Ordering::Relaxed);
                }
            }
            self.reap_voices();
        }

        let finished = Arc::new(AtomicBool::new(false));
        self.voices.push(EffectVoice {
            playing: voices::Playing {
                id: self.next_voice,
                priority: ask.priority,
                started: Instant::now(),
            },
            cue: id,
            finished: Arc::clone(&finished),
        });
        self.next_voice += 1;
        self.copies[id] += 1;
        if let Some(mixer) = &self.mixer {
            mixer.add(Box::new(Done::new(input, finished)));
        }
    }

    fn reap_voices(&mut self) {
        self.voices.retain(|voice| {
            if voice.finished.load(Ordering::Relaxed) {
                self.copies[voice.cue] -= 1;
                return false;
            }
            true
        });
    }

    /// Asks for `music`, or silence: a change crossfades, and the same music plays on.
    fn music(&mut self, music: Option<Music>) {
        if music == self.wanted {
            return;
        }
        self.wanted = music;
        self.ticket += 1;
        self.next = None;
        let opened = music.is_some() && self.open_output();
        if opened || self.mixer.is_none() {
            self.playing = None;
        }
        if self.mixer.is_none() {
            self.dropped += 1;
            return;
        }
        match music {
            None => self.fade_out(),
            Some(music) => self.decode_wanted(music),
        }
    }

    fn decode_wanted(&mut self, music: Music) {
        let Some(n) = self.resumed(music) else {
            let n = self.rotate(music);
            self.decode(music, n, Use::Start);
            return;
        };
        match self.early.take() {
            Some(Early::Ready(clip)) => self.start(clip, n),
            // `early_decoded` starts it when it arrives.
            Some(Early::Decoding) => self.early = Some(Early::Decoding),
            None => self.decode(music, n, Use::Start),
        }
    }

    /// Which variant of `music` plays next: each in turn, from one chosen at random.
    fn rotate(&mut self, music: Music) -> usize {
        let at = files::MUSIC
            .iter()
            .position(|other| *other == music)
            .unwrap_or(0);
        let count = self.manifest.track(music).variants;
        let n = match self.rotation[at] {
            Some(n) => n,
            None => self.below(count),
        };
        self.rotation[at] = Some((n + 1) % count);
        n
    }

    /// Decodes variant `n` of `music` on a worker, which sends it back for `use_for`.
    fn decode(&mut self, music: Music, n: usize, use_for: Use) {
        let manifest = self.manifest.clone();
        let sender = self.sender.clone();
        let ticket = self.ticket;
        // A finished worker's handle needs no join: the registry drops its entry by itself.
        self.decoders.retain(|decoder| !decoder.is_finished());
        self.decoders.push(spawn_named("music decoder", move || {
            let clip = files::decode_music(&manifest, music, n);
            let _ = sender.send(Message::Track {
                ticket,
                use_for,
                variant: n,
                clip,
            });
        }));
    }

    /// Moves the track playing to the ones fading out.
    fn fade_out(&mut self) {
        self.publish(None);
        if let Some(playing) = self.playing.take() {
            let from = playing.player.volume();
            self.fading.push(Fading {
                player: playing.player,
                from,
                started: Instant::now(),
            });
        }
    }

    /// Crossfades to `clip`, a variant of the music wanted. A loop plays twice before the next
    /// variant in its rotation takes over (`PLAYS_PER_TRACK` in `sound.ts`), or for ever when
    /// it has only one. The variant the previous version of the library was playing starts
    /// where it would have got to had it never stopped, and at once rather than fading in,
    /// since it plays on.
    fn start(&mut self, clip: Clip, variant: usize) {
        let Some(music) = self.wanted.filter(|_| self.mixer.is_some()) else {
            return;
        };
        let track = self.manifest.track(music);
        let rotates = track.looped() && track.variants > 1;
        let resumed = self
            .resume
            .take_if(|resume| resume.position.music == music && resume.position.variant == variant)
            .map(|resume| {
                resume_offset(resume.position.at + resume.taken.elapsed(), clip.seconds())
            });
        if resumed.is_some() {
            self.early = None;
        }
        self.play_track(clip, music, variant, resumed);
        if rotates {
            let n = self.rotate(music);
            self.decode(music, n, Use::Next);
        }
        self.poll();
    }

    fn play_track(&mut self, clip: Clip, music: Music, variant: usize, resumed: Option<Duration>) {
        let Some(mixer) = &self.mixer else {
            return;
        };
        let (player, source) = Player::new();
        player.set_volume(0.0);
        let looped = self.manifest.track(music).looped();
        let offset = resumed.unwrap_or_default();
        player.append(clip.buffer.clone().skip_duration(offset));
        if looped {
            player.append(clip.buffer.clone());
        }
        mixer.add(Box::new(source));
        self.fade_out();
        let fade_in = if looped && resumed.is_none() {
            CROSSFADE
        } else {
            STING_FADE
        };
        self.playing = Some(Playing {
            player,
            music,
            variant,
            clip,
            started: Instant::now(),
            offset,
            fade_in,
        });
    }

    /// Moves the fades on, ends silent tracks, and moves a looping track on: to the next
    /// variant of its rotation as its second play nears its end, or round again.
    fn poll(&mut self) {
        if self.mixer.is_none() {
            return;
        }
        let now = Instant::now();
        self.fading.retain(|fading| {
            let gone = now.duration_since(fading.started).as_secs_f32() / CROSSFADE.as_secs_f32();
            fading
                .player
                .set_volume(fading.from * (1.0 - gone).max(0.0));
            gone < 1.0
        });
        let Some(playing) = &self.playing else {
            return;
        };
        let faded = (now.duration_since(playing.started).as_secs_f32()
            / playing.fade_in.as_secs_f32())
        .min(1.0);
        playing.player.set_volume(self.levels.music * faded);
        let played = playing.offset + now.duration_since(playing.started);
        self.publish(Some(Position {
            music: playing.music,
            variant: playing.variant,
            at: resume_offset(played, playing.clip.seconds()),
        }));
        let track = self.manifest.track(playing.music);
        if !track.looped() || playing.player.len() > 1 {
            return;
        }
        // A loop with one variant plays round again. So does a loop whose next variant was not
        // decoded before this one ended (its file was missing, or its worker was slow), rather
        // than leaving the music silent until the music changes.
        if track.variants == 1 || playing.player.empty() {
            playing.player.append(playing.clip.buffer.clone());
            return;
        }
        let left = playing.clip.seconds() - playing.player.get_pos().as_secs_f64();
        if left <= CROSSFADE.as_secs_f64()
            && let Some((next, variant)) = self.next.take()
        {
            self.start(next, variant);
        }
    }

    /// Writes where the track playing is for `Audio::position`, or that none plays.
    fn publish(&self, position: Option<Position>) {
        *self
            .position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = position;
    }
}

#[cfg(test)]
mod tests {
    use super::Levels;

    #[test]
    fn master_zero_silences_both_and_fifty_halves_both() {
        let full = Levels::of(100, 40, 80, false);
        assert_eq!((full.music, full.effects), (0.4, 0.8));
        let half = Levels::of(50, 40, 80, false);
        assert_eq!(
            (half.music, half.effects),
            (full.music / 2.0, full.effects / 2.0)
        );
        let none = Levels::of(0, 40, 80, false);
        assert_eq!((none.music, none.effects), (0.0, 0.0));
        let muted = Levels::of(100, 40, 80, true);
        assert_eq!((muted.music, muted.effects), (0.0, 0.0));
    }
}
