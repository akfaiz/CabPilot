package com.akfaiz.cabpilot.ui.speech

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.provider.Settings
import android.speech.tts.TextToSpeech
import android.speech.tts.Voice
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.core.domain.guidance.Spoken
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.spokenFeet
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A speech engine of the device that has started (nothing is downloaded or sent anywhere by the app). The words are
 * `strings.xml` in the language of the app when they are translated to it and the engine has a voice for it, else in
 * English, so the words and the voice always agree.
 */
internal class Speech private constructor(
    private val engine: TextToSpeech,
    private val language: Locale,
    /** It speaks English for want of a voice for the language of the app. */
    val isInstead: Boolean,
    private val found: List<Voice>,
    private val resources: Resources,
    /** How fast the device is set to speak. */
    private val deviceRate: Float,
) {
    /** What the driver can choose from. */
    val voices: List<SpokenVoice> = voicesFor(language, found.filter { ENGINES_CHOICE !in it.features.orEmpty() }.map { SpokenVoice(it.name, it.locale, it.isOffline) })

    /** Speaks from now on as [voice] says. A voice that is not there, as after another language was chosen, leaves the choice to the engine. */
    fun use(voice: VoiceSettings) {
        val chosen = voices.firstOrNull { it.name == voice.voice }?.let { found.first { its -> its.name == it.name } }
        if (chosen == null || engine.setVoice(chosen) != TextToSpeech.SUCCESS) engine.language = language
        engine.setSpeechRate(deviceRate * voice.rate.factor)
    }

    /**
     * Says [spoken] after what is being said: a crossing and the turn behind it can be due together, and neither may cut
     * the other. With [atOnce] it cuts that short.
     */
    fun say(spoken: Spoken, units: UnitSystem, atOnce: Boolean = false) {
        engine.speak(wordsOf(spoken, units), if (atOnce || spoken.leaveNow) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD, null, spoken.key)
    }

    private fun wordsOf(spoken: Spoken, units: UnitSystem): String = spokenWords(
        spoken,
        string = { id, args -> resources.getString(id, *args.toTypedArray()) },
        inMeters = { meters, what ->
            if (units == UnitSystem.METRIC) {
                resources.getQuantityString(R.plurals.speak_in_meters, meters, meters, what)
            } else {
                Display.spokenFeet(meters)?.let { resources.getQuantityString(R.plurals.speak_in_feet, it, it, what) }
                    ?: resources.getString(R.string.speak_in_half_mile, what)
            }
        },
    )

    companion object {
        /** Null when [engine] has no voice for the language of the app, nor for English. It asks the engine, which can take a while. */
        fun of(context: Context, engine: TextToSpeech): Speech? {
            val wanted = spokenLanguage(Locale.getDefault())
            val language = listOf(wanted, Locale.ENGLISH)
                .firstOrNull { engine.setLanguage(it) >= TextToSpeech.LANG_AVAILABLE } ?: return null
            val configuration = Configuration(context.resources.configuration).apply { setLocale(language) }
            return Speech(
                engine,
                language,
                isInstead = language != wanted,
                engine.voices.orEmpty().toList(),
                context.createConfigurationContext(configuration).resources,
                Settings.Secure.getInt(context.contentResolver, Settings.Secure.TTS_DEFAULT_RATE, 100) / 100f,
            )
        }

        /** Google's engine lists its own choice for each language as one more voice, which is what the driver has by choosing none. */
        private const val ENGINES_CHOICE = "legacySetLanguageVoice"

        private val Voice.isOffline: Boolean
            get() = !isNetworkConnectionRequired && TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED !in features.orEmpty()
    }
}

internal sealed interface SpeechState {
    /** Not asked for, or on its way. */
    data object Starting : SpeechState

    /** The device has no engine that starts, or it has no voice to speak with. */
    data object Silent : SpeechState

    class Ready(val speech: Speech) : SpeechState
}

/** The engine that [voice] names, or the device's own where that is gone, for as long as this is shown and [enabled]. */
@Composable
internal fun rememberSpeech(voice: VoiceSettings, enabled: Boolean = true): SpeechState {
    val context = LocalContext.current
    var started by remember { mutableStateOf<TextToSpeech?>(null) }
    var state by remember { mutableStateOf<SpeechState>(SpeechState.Starting) }
    DisposableEffect(enabled, voice.engine) {
        state = SpeechState.Starting
        var created: TextToSpeech? = null
        var gone = false
        if (enabled) {
            val onStarted = TextToSpeech.OnInitListener { status ->
                if (gone) return@OnInitListener
                if (status == TextToSpeech.SUCCESS) started = created else state = SpeechState.Silent
            }
            created = TextToSpeech(context.applicationContext, onStarted, voice.engine)
        }
        onDispose {
            gone = true
            started = null
            created?.stop()
            created?.shutdown()
        }
    }
    LaunchedEffect(started) {
        val engine = started ?: return@LaunchedEffect
        state = withContext(Dispatchers.IO) { Speech.of(context, engine) }?.let(SpeechState::Ready) ?: SpeechState.Silent
    }
    // Before anything is said with it: who asks for the speech has its effects after this one.
    LaunchedEffect(state, voice.voice, voice.rate) { (state as? SpeechState.Ready)?.speech?.use(voice) }
    return state
}

/** An app on the device that can speak. [id] is its package. */
internal data class SpeechEngine(val id: String, val name: String)

/**
 * From Android 15 on Samsung's engine speaks for Samsung's own apps alone. Asked for by another, Android starts the
 * next engine and tells nobody, so it would look like a choice and change nothing.
 */
private const val SAMSUNG_ENGINE = "com.samsung.SMT"

/** The engines that would speak for this app. */
internal fun speechEngines(context: Context): List<SpeechEngine> {
    val packages = context.packageManager
    return packages.queryIntentServices(Intent(TextToSpeech.Engine.INTENT_ACTION_TTS_SERVICE), 0)
        .map { SpeechEngine(it.serviceInfo.packageName, it.loadLabel(packages).toString()) }
        .filter { it.id != SAMSUNG_ENGINE || Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM }
        .distinctBy { it.id }
        .sortedBy { it.name }
}
