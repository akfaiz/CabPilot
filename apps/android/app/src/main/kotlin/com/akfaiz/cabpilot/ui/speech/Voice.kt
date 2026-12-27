package com.akfaiz.cabpilot.ui.speech

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.core.domain.Cue
import com.akfaiz.cabpilot.core.presentation.CueNotices

/** Says each new one of the turn announcements that hold now ([cues]), while [voice] is on. One made while it is off, or has yet to start, is not said later. */
@Composable
internal fun Voice(cues: List<Cue>, voice: VoiceSettings, units: UnitSystem) {
    val speech = (rememberSpeech(voice, enabled = voice.on) as? SpeechState.Ready)?.speech
    val notices = remember { CueNotices() }
    LaunchedEffect(cues) { for (cue in notices.see(cues)) speech?.say(cue, units) }
}
