# Called from Rust through JNI by name: keep the bridge and its members.
-keep class com.tecnolegend.tecnomusic.TecnoBridge { *; }
-keep class com.tecnolegend.tecnomusic.NowPlaying { *; }
-keep class dev.dioxus.main.** { *; }
-keepclasseswithmembernames class * { native <methods>; }
# Discord's SDK is reached by name, from Kotlin and from its own native library.
-keep class com.discord.** { *; }
-dontwarn com.discord.**
# Only its sign-in screen needs this, and TecnoMusic has no Discord sign-in.
-dontwarn androidx.browser.**
