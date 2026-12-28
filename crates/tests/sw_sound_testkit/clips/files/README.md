# Clips of more sound formats

Every file here was made with ffmpeg 9.1, one with lame 4.0 too, from a formula; no recording and no downloaded file is among them. A clip is
silence with one click at 0.9 of full scale, then a sine of 1 kHz at half of full scale (a quarter in the right channel).
`src/files.rs` holds the rate, length, click and start of the sine of each.

The source is `aevalsrc`, with a rate R, the sample C of the click, the first sample T of the sine and a length D in seconds:

```sh
sound() {
  echo "aevalsrc=exprs='if(eq(n\,$2)\,0.9\,if(gte(n\,$3)\,0.5*sin(2*PI*1000*t)\,0))|if(eq(n\,$2)\,0.9\,if(gte(n\,$3)\,0.25*sin(2*PI*1000*t)\,0))':s=$1:d=$4"
}
CODED=$(sound 44100 2000 5000 0.25)
LOSSLESS=$(sound 22050 1000 2500 0.2)
PLAIN=$(sound 8000 200 400 0.1)
```

Each command below begins with `ffmpeg -bitexact -f lavfi -i "$SOURCE"` and ends with the name of the file.

| File | Source | Options |
|---|---|---|
| `lame.mp3` | `CODED` | `-c:a libmp3lame -b:a 128k -id3v2_version 3 -metadata title=tone -ac 2` |
| `plain.mp3` | `CODED` | `-ac 1 -c:a libmp3lame -b:a 64k -write_xing 0 -id3v2_version 0` |
| `aac.m4a` | `CODED` | `-c:a aac -b:a 128k -metadata title=tone` |
| `alac.m4a` | `LOSSLESS` | `-c:a alac -metadata title=tone` |
| `alac24.m4a` | `LOSSLESS` | `-c:a alac -sample_fmt s32p -ac 1` |
| `alac.caf` | `LOSSLESS` | `-c:a alac -ac 1` |
| `ac3.mp4` | `CODED` | `-c:a ac3 -b:a 96k -ac 1` |
| `frag.mp4` | `CODED` | `-c:a aac -ac 1 -b:a 64k -movflags frag_keyframe+empty_moov` |
| `tone.aiff`, `tone.caf` | `PLAIN` | `-c:a pcm_s16be` |
| `tone24.aiff` | `PLAIN` | `-c:a pcm_s24be` |
| `sowt.aifc` | `PLAIN` | `-c:a pcm_s16le -f aiff` |
| `tone32.aifc` | `PLAIN` | `-c:a pcm_f32be -f aiff` |
| `tone32.caf` | `PLAIN` | `-c:a pcm_f32le` |
| `tone.w64` | `PLAIN` | `-c:a pcm_s16le` |
| `mulaw.w64` | `PLAIN` | `-c:a pcm_mulaw` |
| `tone.rf64` | `PLAIN` | `-c:a pcm_s24le -rf64 always -metadata title=tone -f wav` |
| `tone.wav` | `PLAIN` | `-c:a pcm_s16le -metadata title=tone` |
| `tone24.wav` | `PLAIN` | `-c:a pcm_s24le` |
| `tone32.wav` | `PLAIN` | `-c:a pcm_f32le` |
| `tone.flac` | `LOSSLESS` | `-c:a flac -sample_fmt s16 -frame_size 576 -metadata title=tone` |
| `tone24.flac` | `LOSSLESS` | `-c:a flac -sample_fmt s32 -bits_per_raw_sample 24 -frame_size 576 -ac 1` |

`metaflac --remove --block-type=PADDING --dont-use-padding` then took the empty 8 KiB out of both FLAC files.

`film.mp4` has a picture and two sounds:

```sh
ffmpeg -bitexact -f lavfi -i "$CODED" -f lavfi -i "color=c=red:s=32x32:r=10:d=0.25" -f lavfi -i "$CODED" \
  -map 1:v -map 0:a -map 2:a -c:v mpeg4 -c:a aac -b:a 64k -ac 1 film.mp4
```

`vbr22.mp3` is of one channel. lame encodes it, because ffmpeg writes a delay into MP3 files below 32 kHz that is 529
samples too short:

```sh
ffmpeg -bitexact -f lavfi -i "aevalsrc=exprs='if(eq(n\,1000)\,0.9\,if(gte(n\,2500)\,0.5*sin(2*PI*1000*t)\,0))':s=22050:d=0.25" \
  -c:a pcm_s16le low.wav
lame -V 4 low.wav vbr22.mp3
```

`-ac 1` mixes both channels into one. In Apple Lossless and FLAC that is their mean: the sine is at 0.375 of
full scale, the click at 0.9. In AAC and MP3 it is their sum divided by the square root of 2: 0.53 and 1.27.
