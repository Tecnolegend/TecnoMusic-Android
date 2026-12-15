# Called from Rust through JNI by name: keep the bridge and its members.
-keep class com.tecnolegend.tecnomusic.TecnoBridge { *; }
-keep class com.tecnolegend.tecnomusic.NowPlaying { *; }
-keep class dev.dioxus.main.** { *; }
-keepclasseswithmembernames class * { native <methods>; }
