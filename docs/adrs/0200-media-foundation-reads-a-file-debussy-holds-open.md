# ADR-0200 — Media Foundation reads a file Debussy holds open, and only libraries in the system folder may decode it

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #241
- **Architecture:** [Compressed audio codecs](../architecture/platform.md#compressed-audio-codecs)

## Context

[ADR-0198](0198-windows-codecs-go-through-media-foundation-in.md) limits decoding to three formats and
to Microsoft's decoders. It leaves open how that is enforced. Media Foundation's approved-only policy
still admits a third party's component that is registered with a valid merit value.

## Decision

- Debussy opens the file itself, sharing it for reading and deleting but not writing, so the bytes
  decoded are the bytes checked. Media Foundation gets that open file as a stream, never a path or
  URL, and is started without its network code.
- Debussy closes the file when its decoder or encoder is dropped, though Media Foundation may hold its
  stream for longer. Calls on that stream then fail.
- MPEG-4 goes further only with one `mp4a` audio track, no video track and no data in other files.
  MP3 and ADTS need two frame headers that agree.
- Media Foundation is told the format found, and to use approved components and no local ones.
- After it has chosen, the library holding each component's code is looked up. The parser's must be in
  the system folder. The decoder's must also be `msauddecmft.dll`, `mp3dmod.dll` or
  `msflacdecoder.dll`. An encoder's must be `mfaacenc.dll` or `msflacencoder.dll`. Otherwise the
  file or the export is refused.

## Alternatives considered

- **The approved-only policy alone:** does not exclude every third party, as above.
- **Checking component identifiers (CLSIDs):** another program can register its own library under the
  same identifier. The library that holds the code cannot be misreported that way.
- **Creating each decoder directly, without the source reader:** the choice would be fixed, but the
  parsing and buffering around it would have to be written here.
- **Letting the last reference close the file:** under load, files stayed open after their codec was
  dropped. On the CI runner 9 of 14 runs of the codec tests failed with "being used by another process",
  and none of 28 once Debussy closed the file itself.
- **Accepting a video track and reading only the sound:** Windows' video handling would then see the
  untrusted file.

## Consequences

- A Windows update that renames one of these libraries makes that format refused until the list is
  changed. The CI tests show it on the runner's Windows version only.
- An MPEG-4 file with pictures as a video track, as some audiobooks have, is refused.
- The library check comes after Media Foundation has created the component. A third party's parser
  or decoder that passed the approved-only policy would have been loaded, and a parser would have
  seen the start of the file, before the file is refused.
- While a file is being imported, no other program can write to it.
