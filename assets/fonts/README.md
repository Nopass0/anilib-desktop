# Onest

The native shell uses Onest 2.001, the same upstream revision of the typeface
as Tauri's `@fontsource-variable/onest` 5.3.1 web font. The app embeds static
400, 600 and 700 instances so the pinned GPUI platform backends can select
weight by face even when their text shaper does not apply variable axes.
All 780 mapped upstream codepoints are retained, including Cyrillic, without
requiring a font download or an OS-wide installation.

- Upstream typeface: [The Onest Project](https://github.com/simpals/onest)
- Source: [Google Fonts native TTF](https://github.com/google/fonts/blob/4c1db3aec83c67dd223dd82a68c039cab30917a9/ofl/onest/Onest%5Bwght%5D.ttf)
- Source SHA-256: `966c5c29b4755da84b6854d5c21dd4eaa2420225d0e9874de602de176d4a9f31`
- License: [SIL Open Font License 1.1](Onest-OFL.txt), included in every face's license metadata

The three derivatives were generated with fontTools 4.61.1 using
`instantiateVariableFont(source, {"wght": weight}, updateFontNames=True)`
and the full copyright and license copied into name record 13. No glyph
outlines were manually changed.
