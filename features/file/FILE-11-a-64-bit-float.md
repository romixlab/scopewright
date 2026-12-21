---
id: FILE-11
title: A 64-bit float file loses bits
status: bug
summary: A 64-bit float file is read and stored as 32-bit floats (`sw_sound::Stored::of`), because the file reader decodes no wider float.
related: [FILE-10]
---

The store holds 64-bit floats (FILE-10).
