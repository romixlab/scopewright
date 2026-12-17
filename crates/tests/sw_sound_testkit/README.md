# sw_sound_testkit

Short sound clips written as WAV files, for the tests of the code that opens and plays sound files (FILE-2).

Layer `tests`. `wav` writes mono integer PCM at any rate and width; `saw` makes a sawtooth over a width's full scale.
The tests make their clips with it, so no recording is ever committed.
