# Local quality-switch clips

Two synthetic silent H.264 clips, 9 seconds at 24 fps with every picture
independently seekable; 96×54 cyan and 160×90 blue. No third-party footage,
cookies or live URLs. Run from a disposable test profile only.

Reproduce with ffmpeg by setting `color` and `size` to the two values above:

```sh
ffmpeg -f lavfi -i "color=c=$color:s=$size:r=24:d=9" \
  -c:v libx264 -profile:v baseline -preset fast -pix_fmt yuv420p -g 1 \
  -an -movflags +faststart -map_metadata -1 clip.mp4
base64 -w76 clip.mp4 > clip.mp4.b64
```
