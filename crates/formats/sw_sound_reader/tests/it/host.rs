//! An app that reads one file by the module. It trusts no module: it checks every answer and every frame.

use core::future::poll_fn;
use core::pin::pin;
use core::task::{Context, Poll};
use core::time::Duration;

use eventfull_feed::{Broken, Carrier, FeedReader, LinkOptions, MemoryEnd, MemoryLink, News, ReadItems as _, Receiver, SampleValues};
use eventfull_feed_api::{AttachOwned, FrameOwned, HowOwned, Limits, RunId};
use eventfull_reader_module::Module;
use eventfull_reader_module::api::{
    Ask, FileHeadOwned, FileInfoOwned, FoundOwned, HEAD_BYTES_MAX, JobCheck, NextOwned, ReadBreach, ReaderModule, RequestOwned, RestOwned,
    StepOwned, Sure, WantedOwned, WantedRecordingOwned, defined_clock,
};
use eventfull_reader_module::module_api::GroupValueOwned;
use eventfull_reader_module::tables::{JobErrorOwned, JobId};
use eventfull_time::Tick;
use futures_lite::future::block_on;
use sw_sound_reader::{FILES, SOUND, module};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Bytes;
use ww_tape::{DescribeOwned, Ratio64, TrackKindOwned};

use crate::direct::add_gap;

/// What came of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Got {
    pub found: FoundOwned,
    /// Every value as it was stored. Nothing stands for a gap: a damaged file may state one of billions of samples.
    pub values: Vec<f64>,
    /// The first sample lost of each gap, and how many.
    pub gaps: Vec<(u64, u64)>,
    /// The number of samples, once the track ended.
    pub end: Option<u64>,
    pub rest: RestOwned,
}

impl Got {
    /// The channels of the track.
    pub fn channels(&self) -> usize {
        match &self.found.recordings[0].tracks[0].def.kind {
            TrackKindOwned::Series(grid) => grid.channels.0 as usize,
            other => panic!("no series: {other:?}"),
        }
    }

    /// The samples that came so far, gaps counted.
    pub fn samples(&self) -> u64 {
        let lost: u64 = self.gaps.iter().map(|(_, lost)| lost).sum();
        (self.values.len() / self.channels()) as u64 + lost
    }

    /// Every sentence on what is left out, those of the start first.
    pub fn left_out(&self) -> Vec<&str> {
        self.found.left_out.iter().chain(&self.rest.left_out).map(|left| left.text.as_str()).collect()
    }
}

/// A file and how it is read.
#[derive(Debug, Clone)]
pub struct Job<'a> {
    pub reader: &'a str,
    pub name: &'a str,
    pub file: &'a [u8],
    pub settings: Vec<GroupValueOwned>,
    /// The frames that may be on their way.
    pub window: usize,
    /// The most bytes of a frame.
    pub frame: u32,
}

impl<'a> Job<'a> {
    /// The sound file `file`, called `name`.
    pub fn new(name: &'a str, file: &'a [u8]) -> Self {
        Self {
            reader: FILES,
            name,
            file,
            settings: vec![],
            window: 8,
            frame: 64 << 10,
        }
    }

    /// Reads it: what came, and what bytes the module asked for. An error in words.
    pub fn read(&self) -> Result<(Got, Vec<Ask>), String> {
        block_on(read(&module(), self))
    }

    /// What comes of it.
    pub fn got(&self) -> Got {
        self.read().unwrap_or_else(|e| panic!("{}: {e}", self.name)).0
    }
}

/// How sure each reader is of a file, by its id, and why.
pub fn guesses(name: &str, file: &[u8]) -> Vec<(String, Sure, String)> {
    let module = module();
    let head = FileHeadOwned {
        file: FileInfoOwned { name: name.to_owned(), size: file.len() as u64 },
        head: file[..file.len().min(HEAD_BYTES_MAX)].to_vec(),
    };
    head.check().expect("a head an app may send");
    let readers = module.readers().readers;
    let recognised = block_on(module.recognise(&CallContext::local(), head)).expect("an answer");
    recognised.check(readers.len()).expect("an answer an app accepts");
    let guesses = recognised.guesses.into_iter();
    guesses
        .map(|guess| (readers[usize::from(guess.reader)].id.clone(), guess.sure, guess.reason))
        .collect()
}

/// Counts the frames that this side took.
struct Counted {
    inner: MemoryEnd,
    frames: u64,
}

impl Carrier for Counted {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Broken>> {
        self.inner.poll_ready(cx)
    }

    fn send(&mut self, frame: FrameOwned) -> Result<(), Broken> {
        self.inner.send(frame)
    }

    fn poll_receive(&mut self, cx: &mut Context<'_>) -> Poll<Result<FrameOwned, Broken>> {
        let polled = self.inner.poll_receive(cx);
        self.frames += u64::from(matches!(polled, Poll::Ready(Ok(_))));
        polled
    }

    fn taken(&self) -> u64 {
        self.inner.taken()
    }
}

/// The feed of the recording.
struct Feed {
    reader: FeedReader<Counted>,
    is_over: bool,
}

impl Feed {
    /// Lets the link work while `call` runs: the module waits in it for the count of the frames taken here, and a carrier
    /// sends that only when it is polled.
    async fn during<T>(&mut self, call: impl Future<Output = T>) -> T {
        let mut call = pin!(call);
        poll_fn(|cx| {
            // a broken link ends the call by itself
            drop(self.reader.carrier_mut().poll_ready(cx));
            call.as_mut().poll(cx)
        })
        .await
    }

    /// Takes frames until `until` of them are taken.
    async fn take(&mut self, until: u64, check: &mut JobCheck, got: &mut Got) -> Result<(), String> {
        while self.reader.carrier_mut().frames < until {
            // a block may need frames that the module sends only in its next call: what counts is the frames, not the news
            let next = poll_fn(|cx| match self.reader.poll_next(cx) {
                Poll::Pending if self.reader.carrier_mut().frames >= until => Poll::Ready(None),
                polled => polled.map(Some),
            });
            let Some(news) = next.await else { break };
            let Some(news) = news.map_err(|e| format!("{e:?}"))? else {
                self.is_over = true;
                break;
            };
            tell(news, check, got)?;
        }
        check.frames(self.reader.carrier_mut().frames).map_err(host)?;
        if self.is_over {
            check.ended(0, true).map_err(host)?;
        }
        Ok(())
    }
}

/// A breach of the contract that this side found.
fn host(breach: ReadBreach) -> String {
    format!("host: {breach}")
}

/// The answer of a call, or its error in words.
fn said<T: core::fmt::Debug>(answer: Result<T, CallError<JobErrorOwned>>) -> Result<T, String> {
    answer.map_err(|error| match error {
        CallError::Api(JobErrorOwned::Failed { reason } | JobErrorOwned::Unfit { reason, .. } | JobErrorOwned::TooLarge { reason }) => {
            reason
        }
        other => format!("{other:?}"),
    })
}

/// The numbers of `values`, exactly.
fn numbers(values: &SampleValues) -> Vec<f64> {
    match values {
        SampleValues::I16(values) => values.iter().map(|value| f64::from(*value)).collect(),
        SampleValues::I32(values) => values.iter().map(|value| f64::from(*value)).collect(),
        SampleValues::F32(values) => values.iter().map(|value| f64::from(*value)).collect(),
        other => panic!("no sound is stored as {:?}", other.scalar()),
    }
}

/// Takes in `news` of the track.
fn tell(news: News, check: &mut JobCheck, got: &mut Got) -> Result<(), String> {
    match news {
        News::Define(define) => match *define {
            DescribeOwned::Clock(def) => {
                let clock = defined_clock(&def).ok_or("no clock of a recording")?;
                check.clock_defined(def.number, &clock).map_err(host)
            }
            DescribeOwned::Track(def) => check.track_defined(&def).map_err(host),
            _ => Ok(()),
        },
        News::Samples(batch) => {
            let period = Ratio64::new(1, 1).expect("a ratio");
            assert_eq!(
                batch.grid.tick(period, batch.first_item),
                Some(batch.first_item.get().cast_signed()),
                "a tick a sample"
            );
            assert_eq!(batch.first_tick, batch.first_item.get().cast_signed());
            assert_eq!(got.samples(), batch.first_item.get(), "samples in their place");
            got.values.extend(numbers(&batch.values));
            let last = Tick((batch.first_item.get() + batch.len() as u64 - 1).cast_signed());
            check.items(batch.track, batch.first_item, batch.len() as u64, last).map_err(host)
        }
        News::Gap(gap) => {
            assert_eq!(got.samples(), gap.first_item.get(), "a gap in its place");
            add_gap(&mut got.gaps, (gap.first_item.get(), gap.items));
            check.gap(&gap).map_err(host)
        }
        News::Mark(_) => Ok(()),
        News::End(end) => {
            assert_eq!(end.how, HowOwned::Finished);
            got.end = Some(end.items.get());
            check.track_ended(&end).map_err(host)
        }
        other => Err(format!("not of a sound: {other:?}")),
    }
}

/// A file while it is read.
struct Reading<'a> {
    module: &'a Module,
    job: &'a Job<'a>,
    id: JobId,
    check: JobCheck,
    feed: Option<Feed>,
    got: Got,
    asks: Vec<Ask>,
}

async fn read(module: &Module, job: &Job<'_>) -> Result<(Got, Vec<Ask>), String> {
    let cx = CallContext::local();
    let size = job.file.len() as u64;
    let request = RequestOwned {
        reader: job.reader.to_owned(),
        file: FileInfoOwned { name: job.name.to_owned(), size },
        settings: job.settings.clone(),
    };
    let id = said(module.begin(&cx, request).await)?;
    let mut reading = Reading {
        module,
        job,
        id,
        check: JobCheck::new(size),
        feed: None,
        got: Got::default(),
        asks: vec![],
    };
    let done = reading.run(&cx).await;
    module.cancel(&cx, id).await.expect("a job can be cancelled");
    done.map(|()| (reading.got, reading.asks))
}

impl Reading<'_> {
    async fn run(&mut self, cx: &CallContext) -> Result<(), String> {
        let mut step = self.take(cx).await?;
        loop {
            self.check.step(&step).map_err(host)?;
            step = match step.next {
                NextOwned::Give(ask) => self.give(cx, ask).await?,
                NextOwned::Choose(found) => self.choose(cx, found).await?,
                NextOwned::Open { recording } => {
                    assert_eq!(recording, 0, "a file is one recording");
                    self.attach()?;
                    self.take(cx).await?
                }
                NextOwned::Room { until, .. } => {
                    let feed = self.feed.as_mut().expect("a feed is attached");
                    feed.take(until, &mut self.check, &mut self.got).await?;
                    self.take(cx).await?
                }
                NextOwned::Take { .. } => self.take(cx).await?,
                NextOwned::Done(rest) => {
                    self.got.rest = rest;
                    return Ok(());
                }
                NextOwned::Unknown(_) => unreachable!("the check refuses it"),
            };
        }
    }

    async fn take(&mut self, cx: &CallContext) -> Result<StepOwned, String> {
        self.check.take().map_err(host)?;
        let call = self.module.take(cx, self.id);
        said(match &mut self.feed {
            Some(feed) => feed.during(call).await,
            None => call.await,
        })
    }

    async fn give(&mut self, cx: &CallContext, ask: Ask) -> Result<StepOwned, String> {
        self.asks.push(ask);
        let bytes = self.job.file[ask.at as usize..][..ask.len as usize].to_vec();
        self.check.give(bytes.len()).map_err(host)?;
        said(self.module.give(cx, self.id, bytes).await)
    }

    async fn choose(&mut self, cx: &CallContext, found: FoundOwned) -> Result<StepOwned, String> {
        self.got.found = found;
        let recordings = vec![WantedRecordingOwned { recording: 0, tracks: vec![SOUND] }];
        let wanted = WantedOwned { parts: vec![], recordings };
        self.check.read(&wanted).map_err(host)?;
        said(self.module.read(cx, self.id, wanted).await)
    }

    /// Attaches a feed over a link in memory that neither delays nor breaks.
    fn attach(&mut self) -> Result<(), String> {
        let options = LinkOptions {
            frames_max: self.job.window,
            delay_max: Duration::ZERO,
            cut_permille: 0,
            break_permille: 0,
        };
        let (theirs, ours) = MemoryLink::new(1, options).connect();
        let limits = Limits { frame: Bytes::new(self.job.frame), ..Limits::DEFAULT };
        let output = RunId { record: [7; 16], nonce: 1 };
        let request = AttachOwned {
            number: 1,
            inputs: vec![],
            output,
            go_on: vec![],
            limits,
            delay_max: eventfull_feed_api::DELAY_MAX,
        };
        self.module.attach(&request, Box::new(theirs)).map_err(|e| format!("{e:?}"))?;
        self.check.attached(1).map_err(host)?;
        let mut reader = FeedReader::new(Counted { inner: ours, frames: 0 }, Receiver::new(limits));
        reader.begin_output(output, &[]);
        self.feed = Some(Feed { reader, is_over: false });
        Ok(())
    }
}
