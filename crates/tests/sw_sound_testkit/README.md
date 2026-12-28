# sw_sound_testkit

Short sound clips, written as WAV and FLAC files or encoded in Ogg files, for the tests of the code that opens and plays sound files (FILE-2).

Layer `tests`. `wav` writes mono integer PCM at any rate and width; `saw` makes a sawtooth over a width's full scale.
The tests make their clips with it, so no recording is ever committed. `ogg` holds tones in Opus
and Vorbis, which ffmpeg made and encoded; no encoder of these is written here. `files` holds one short sound in WAV, FLAC,
MP3, MP4, AIFF, CAF, Wave64 and RF64 files; `clips/files/README.md` says how each was made (FILE-22). `asking` makes a file
that lacks its bytes until they are asked for, for the readers that go on where they stopped.
