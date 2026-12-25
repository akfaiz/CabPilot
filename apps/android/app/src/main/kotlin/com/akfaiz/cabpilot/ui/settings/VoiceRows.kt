package com.akfaiz.cabpilot.ui.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.core.domain.SpeechRate
import com.akfaiz.cabpilot.core.domain.UnitSystem
import com.akfaiz.cabpilot.core.domain.VoiceSettings
import com.akfaiz.cabpilot.core.domain.guidance.LaneChoice
import com.akfaiz.cabpilot.core.domain.guidance.Spoken
import com.akfaiz.cabpilot.core.domain.guidance.Turn
import com.akfaiz.cabpilot.ui.components.ActionButton
import com.akfaiz.cabpilot.ui.components.ActionKind
import com.akfaiz.cabpilot.ui.components.DropdownRow
import com.akfaiz.cabpilot.ui.components.RowLine
import com.akfaiz.cabpilot.ui.components.SwitchRow
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.speech.Speech
import com.akfaiz.cabpilot.ui.speech.SpeechState
import com.akfaiz.cabpilot.ui.speech.numberIn
import com.akfaiz.cabpilot.ui.speech.rememberSpeech
import com.akfaiz.cabpilot.ui.speech.speechEngines
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType
import java.util.Locale

/** Whether the directions are spoken and, while they are, how, with a way to hear it. */
@Composable
internal fun VoiceRows(voice: VoiceSettings, units: UnitSystem, onVoice: (VoiceSettings) -> Unit) {
    SwitchRow(stringResource(R.string.settings_voice_on), stringResource(R.string.settings_voice_on_note), voice.on, { onVoice(voice.copy(on = it)) })
    AnimatedVisibility(voice.on, enter = expandVertically(tween(220)) + fadeIn(tween(180)), exit = shrinkVertically(tween(180)) + fadeOut(tween(120))) {
        SpeechRows(voice, units, onVoice)
    }
}

/** The engine, its voice and the speed. The engine runs only while these are shown. */
@Composable
private fun SpeechRows(voice: VoiceSettings, units: UnitSystem, onVoice: (VoiceSettings) -> Unit) {
    val context = LocalContext.current
    val engines = remember(context) { speechEngines(context) }
    val state = rememberSpeech(voice)
    val speech = (state as? SpeechState.Ready)?.speech
    Column {
        RowLine()
        // One engine is the device's own: nothing to choose.
        if (engines.size > 1) {
            DropdownRow(stringResource(R.string.settings_speech_engine), listOf(null) + engines, engines.firstOrNull { it.id == voice.engine }, { onVoice(voice.withEngine(it?.id)) }) {
                it?.name ?: stringResource(R.string.speech_engine_default)
            }
            RowLine()
        }
        // By name: the one chosen is known before the engine has told of its voices.
        val names = speech?.voices.orEmpty().map { it.name }
        DropdownRow(
            stringResource(R.string.settings_speech_voice), listOf(null) + names,
            voice.voice?.takeIf { it in names || state == SpeechState.Starting }, { onVoice(voice.copy(voice = it)) },
        ) { name -> if (name == null) stringResource(R.string.speech_voice_auto) else voiceName(name, speech) }
        RowLine()
        SegmentsRow(stringResource(R.string.settings_speech_rate), null, SpeechRate.entries, voice.rate, { onVoice(voice.copy(rate = it)) }) { stringResource(rateName(it)) }
        RowLine()
        Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            ActionButton(stringResource(R.string.settings_speech_try), { speech?.say(Sample, units, atOnce = true) }, kind = ActionKind.QUIET, enabled = speech != null)
            val note = when {
                state == SpeechState.Silent -> R.string.speech_none_note
                speech?.isInstead == true -> R.string.speech_english_note
                // Google's engine gets one by itself once it was asked to speak the language.
                speech?.voices?.isEmpty() == true -> R.string.speech_online_note
                else -> null
            }
            if (note != null) Text(stringResource(note), style = CabType.note, color = Cab.colors.inkQuiet)
        }
    }
}

/** An announcement with all it can have: a distance, a turn and the lanes. */
private val Sample = Spoken("sample", Turn.RIGHT, exit = 0, inMeters = 300, lanes = LaneChoice(LaneChoice.Side.RIGHT, 2))

/** A number, after the country where the language is spoken in several. */
@Composable
private fun voiceName(name: String, speech: Speech?): String {
    val voices = speech?.voices.orEmpty()
    val voice = voices.firstOrNull { it.name == name } ?: return stringResource(R.string.speech_voice_loading)
    val number = voice.numberIn(voices)
    if (voices.all { it.country == voice.country }) return stringResource(R.string.speech_voice_number, number)
    val country = Locale.Builder().setRegion(voice.country).build().displayCountry
    return stringResource(R.string.speech_voice_country, country, number)
}

private fun rateName(rate: SpeechRate): Int = when (rate) {
    SpeechRate.SLOW -> R.string.speech_rate_slow
    SpeechRate.NORMAL -> R.string.speech_rate_normal
    SpeechRate.FAST -> R.string.speech_rate_fast
}
