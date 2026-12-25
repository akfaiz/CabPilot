package com.akfaiz.cabpilot.ui.speech

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.core.domain.guidance.Spoken

/** Says each new turn announcement, while [voice] is on. `GuidanceSession` says what to announce. */
@Composable
internal fun Voice(spoken: Spoken?, voice: VoiceSettings, units: UnitSystem) {
    val speech = (rememberSpeech(voice, enabled = voice.on) as? SpeechState.Ready)?.speech
    LaunchedEffect(spoken?.key, speech) { if (spoken != null) speech?.say(spoken, units) }
}
