// The only code that touches Discord's Social SDK. Called by DiscordPresence.kt,
// always on the same thread. Built by `cargo xtask android` when the SDK is there.
#include <jni.h>
#include <android/log.h>

#include <memory>
#include <optional>
#include <string>

#define DISCORDPP_IMPLEMENTATION
#include "discordpp.h"

namespace {

std::shared_ptr<discordpp::Client> client;

// A public link, not an asset from the developer portal: on Android, Discord
// did not resolve the application's own name and assets.
constexpr const char *ICON =
    "https://raw.githubusercontent.com/Tecnolegend/TecnoMusic-Android/main/docs/assets/icon.png";

std::string text(JNIEnv *env, jbyteArray bytes) {
    std::string s(static_cast<size_t>(env->GetArrayLength(bytes)), '\0');
    env->GetByteArrayRegion(bytes, 0, static_cast<jsize>(s.size()), reinterpret_cast<jbyte *>(s.data()));
    return s;
}

}  // namespace

extern "C" JNIEXPORT void JNICALL
Java_com_tecnolegend_tecnomusic_DiscordPresence_nativeStart(JNIEnv *, jclass, jlong app_id) {
    client = std::make_shared<discordpp::Client>();
    // No Connect(): presence goes through the Discord app, without an account link.
    client->SetApplicationId(static_cast<uint64_t>(app_id));
}

extern "C" JNIEXPORT void JNICALL
Java_com_tecnolegend_tecnomusic_DiscordPresence_nativeShow(
    JNIEnv *env, jclass, jbyteArray title, jbyteArray artist, jbyteArray album, jbyteArray image,
    jlong start, jlong end) {
    if (!client) return;
    discordpp::Activity activity;
    activity.SetName("TecnoMusic");
    activity.SetType(discordpp::ActivityTypes::Listening);
    activity.SetDetails(text(env, title));
    if (auto by = text(env, artist); !by.empty()) activity.SetState(by);

    discordpp::ActivityTimestamps clock;
    clock.SetStart(static_cast<uint64_t>(start));
    if (end > 0) clock.SetEnd(static_cast<uint64_t>(end));
    activity.SetTimestamps(clock);

    discordpp::ActivityAssets art;
    auto cover = text(env, image);
    if (cover.empty()) {
        art.SetLargeImage(ICON);
    } else {
        art.SetLargeImage(cover);
        art.SetSmallImage(ICON);
        art.SetSmallText("TecnoMusic");
    }
    if (auto on = text(env, album); !on.empty()) art.SetLargeText(on);
    activity.SetAssets(art);

    client->UpdateRichPresence(activity, [](discordpp::ClientResult result) {
        if (!result.Successful()) {
            __android_log_print(ANDROID_LOG_WARN, "TecnoDiscord", "not shown: %s", result.Error().c_str());
        }
    });
}

extern "C" JNIEXPORT void JNICALL
Java_com_tecnolegend_tecnomusic_DiscordPresence_nativeClear(JNIEnv *, jclass) {
    if (client) client->ClearRichPresence();
}

extern "C" JNIEXPORT void JNICALL
Java_com_tecnolegend_tecnomusic_DiscordPresence_nativeTick(JNIEnv *, jclass) {
    discordpp::RunCallbacks();
}
