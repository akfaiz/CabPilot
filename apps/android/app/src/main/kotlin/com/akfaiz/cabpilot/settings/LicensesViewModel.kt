package com.akfaiz.cabpilot.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The licensed components of the app and, once one was opened, [shown] with the [paragraphs] of its license. */
data class LicensesState(
    val components: List<LicensedComponent> = emptyList(),
    val shown: LicensedComponent? = null,
    val paragraphs: List<String> = emptyList(),
)

/** Reads the licenses only when their screens are opened. */
class LicensesViewModel(
    private val catalog: LicenseCatalog,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val mutableState = MutableStateFlow(LicensesState())
    val state: StateFlow<LicensesState> = mutableState.asStateFlow()

    fun load() {
        viewModelScope.launch { components() }
    }

    /** By name, as that is what outlives the process: the screen can come back before the list was read again. */
    fun show(name: String) {
        viewModelScope.launch {
            val component = components().firstOrNull { it.name == name } ?: return@launch
            if (mutableState.value.shown == component) return@launch
            val paragraphs = withContext(io) { catalog.paragraphs(component) }
            mutableState.update { it.copy(shown = component, paragraphs = paragraphs) }
        }
    }

    private suspend fun components(): List<LicensedComponent> {
        if (mutableState.value.components.isEmpty()) {
            val read = withContext(io) { catalog.components() }
            mutableState.update { it.copy(components = read) }
        }
        return mutableState.value.components
    }
}
