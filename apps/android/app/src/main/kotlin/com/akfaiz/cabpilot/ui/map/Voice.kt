package com.akfaiz.cabpilot.ui.map

import android.content.res.Configuration
import android.speech.tts.TextToSpeech
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.presentation.Display
import com.akfaiz.cabpilot.core.presentation.spokenFeet
import com.akfaiz.cabpilot.core.domain.guidance.Spoken
import java.util.Locale

/**
 * Says each new turn announcement with the device's own speech engine (nothing is downloaded or sent
 * anywhere). `GuidanceSession` says what to announce; the words are `strings.xml` in the language of the
 * device when they are translated to it and the speech engine has a voice for it, else in English, so the words and
 * the voice always agree.
 */
@Composable
fun Voice(spoken: Spoken?, enabled: Boolean, units: UnitSystem) {
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    var engine by remember { mutableStateOf<TextToSpeech?>(null) }
    var language by remember { mutableStateOf(Locale.ENGLISH) }
    DisposableEffect(enabled) {
        var created: TextToSpeech? = null
        if (enabled) {
            created = TextToSpeech(context.applicationContext) { status ->
                if (status == TextToSpeech.SUCCESS) created?.let { language = chooseLanguage(it, spokenLanguage(Locale.getDefault())) }
            }
            engine = created
        }
        onDispose {
            created?.stop()
            created?.shutdown()
            engine = null
        }
    }
    LaunchedEffect(spoken?.key, engine, language, configuration) {
        if (spoken == null) return@LaunchedEffect
        val localized = context.createConfigurationContext(
            Configuration(configuration).apply { setLocale(language) },
        )
        val words = spokenWords(
            spoken,
            string = { id, args -> localized.getString(id, *args.toTypedArray()) },
            inMeters = { meters, what ->
                if (units == UnitSystem.METRIC) {
                    localized.resources.getQuantityString(R.plurals.speak_in_meters, meters, meters, what)
                } else {
                    Display.spokenFeet(meters)?.let { localized.resources.getQuantityString(R.plurals.speak_in_feet, it, it, what) }
                        ?: localized.getString(R.string.speak_in_half_mile, what)
                }
            },
        )
        // After what is being said: a crossing and the turn behind it can be due together, and neither may cut the other.
        engine?.speak(words, TextToSpeech.QUEUE_ADD, null, spoken.key)
    }
}

/** The language the engine will speak: [wanted] when it has a voice for it, else English. */
private fun chooseLanguage(engine: TextToSpeech, wanted: Locale): Locale {
    val result = engine.setLanguage(wanted)
    if (result >= TextToSpeech.LANG_AVAILABLE) return wanted
    engine.language = Locale.ENGLISH
    return Locale.ENGLISH
}
