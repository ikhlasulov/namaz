# Bundled audio

Namaz ships a small audio set:

| File | Purpose | Credit |
| --- | --- | --- |
| `ADHAN.ogg` | Built-in adhan for all prayers | Ahmad bin Abdul-Aziz Al-Nufais |
| `BISMILLAH.ogg` | Startup / Bismillah sound | Mishary Rashid Alafasy |
| `ALIHLAS.ogg` | Short surah for the Quran menu | Mishary Rashid Alafasy |
| `sunnah/ISTIADHA-BISMILLAH.mp3` | Isti'adha and Bismillah before a group of sunnah surahs | Mishary Rashid Alafasy |
| `sunnah/SURAH_018.mp3` | Al-Kahf, Friday reading | Mishary Rashid Alafasy |
| `sunnah/SURAH_032.mp3` | As-Sajda, Friday Fajr and before sleep | Mishary Rashid Alafasy |
| `sunnah/SURAH_067.mp3` | Al-Mulk, before sleep | Mishary Rashid Alafasy |
| `sunnah/SURAH_076.mp3` | Al-Insan, Friday Fajr | Mishary Rashid Alafasy |
| `sunnah/SURAH_112.mp3` | Al-Ikhlas, after every prayer | Mishary Rashid Alafasy |
| `sunnah/SURAH_113.mp3` | Al-Falaq, after every prayer | Mishary Rashid Alafasy |
| `sunnah/SURAH_114.mp3` | An-Nas, after every prayer | Mishary Rashid Alafasy |

The recordings are freely available and may be used by anyone; the reciters
did not state a licence.  See [`audio.LICENSE`](audio.LICENSE).

All bundled files are loudness-normalized to the same integrated level
(about -14 LUFS) and never clip, so the adhan, the short surahs and the sunnah
readings play at a comparable volume.  The isti'adha/Bismillah intro ends with
a short echo tail, so the following surah starts without an abrupt cut.

The `sunnah` set covers every surah used by the automatic reading schedule and
is part of the package, exactly like the adhan.  Users can add their own
adhan, dua, iqama and Quran recordings in **Preferences → Audio**, but the
sunnah schedule always uses the bundled files.  The isti'adha/Bismillah
recording introduces each reading once (including a reading resumed after an
interruption), not every surah in the group.
