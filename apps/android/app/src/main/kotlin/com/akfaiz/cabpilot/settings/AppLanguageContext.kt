package com.akfaiz.cabpilot.settings

import android.content.Context
import android.content.res.Configuration
import com.akfaiz.cabpilot.core.domain.AppLanguage
import java.util.Locale

/**
 * This context with the app's words in [language]. The device's language is kept as it was when the process started,
 * so choosing System after another language goes back to the device's. The default locale follows too, so numbers
 * and the spoken turn-by-turn words agree with what is on screen.
 */
fun Context.inLanguage(language: AppLanguage): Context {
    val device = applicationContext.resources.configuration.locales[0]
    val locale = language.tag?.let(Locale::forLanguageTag) ?: device
    Locale.setDefault(locale)
    val configuration = Configuration(resources.configuration).apply { setLocale(locale) }
    return createConfigurationContext(configuration)
}
