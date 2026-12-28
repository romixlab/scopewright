# sw_sound_files

Sound files opened from any source of bytes, whatever their format: one head, one kind of block, and what was left out
(FILE-22).

Layer `domain`, builds for wasm32. `SoundFile` picks the reader by the file's first bytes. It opens no path, starts no
thread and knows no track; `sw_sound` writes the samples onto one.
