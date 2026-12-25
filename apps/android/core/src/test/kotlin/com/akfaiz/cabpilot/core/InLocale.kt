package com.akfaiz.cabpilot.core

import java.util.Locale

/** What [block] gives while [locale] is the default, so a test of written figures does not depend on the machine's. */
internal fun <T> inLocale(locale: Locale, block: () -> T): T {
    val before = Locale.getDefault()
    Locale.setDefault(locale)
    try {
        return block()
    } finally {
        Locale.setDefault(before)
    }
}
