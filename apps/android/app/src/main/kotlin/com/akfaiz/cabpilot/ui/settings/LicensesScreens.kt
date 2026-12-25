package com.akfaiz.cabpilot.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.akfaiz.cabpilot.R
import com.akfaiz.cabpilot.settings.LicensesState
import com.akfaiz.cabpilot.ui.components.LinkRow
import com.akfaiz.cabpilot.ui.components.Page
import com.akfaiz.cabpilot.ui.components.RowsCard
import com.akfaiz.cabpilot.ui.components.ScreenHeader
import com.akfaiz.cabpilot.ui.components.SectionTitle
import com.akfaiz.cabpilot.ui.components.Text
import com.akfaiz.cabpilot.ui.components.pageEnd
import com.akfaiz.cabpilot.ui.theme.Cab
import com.akfaiz.cabpilot.ui.theme.CabType

/** Everything in the app that has a license, each leading to its text. [scroll] is kept by the caller, so that coming back from a text finds the same place. */
@Composable
fun LicensesScreen(state: LicensesState, scroll: LazyListState, onLoad: () -> Unit, onOpen: (String) -> Unit, onBack: () -> Unit) {
    LaunchedEffect(Unit) { onLoad() }
    Page(toEdge = true) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ScreenHeader(stringResource(R.string.licenses_title), onBack)
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth(), scroll,
                contentPadding = PaddingValues(bottom = pageEnd()), verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(state.components, key = { it.name }, contentType = { "license" }) { component ->
                    RowsCard { LinkRow(component.name, component.license, { onOpen(component.name) }) }
                }
            }
        }
    }
}

/** One license in full, in its own language. */
@Composable
fun LicenseScreen(name: String, state: LicensesState, onLoad: (String) -> Unit, onBack: () -> Unit) {
    LaunchedEffect(name) { onLoad(name) }
    val component = state.shown?.takeIf { it.name == name }
    Page(toEdge = true) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ScreenHeader(name, onBack)
            if (component != null) {
                SelectionContainer(Modifier.weight(1f)) {
                    LazyColumn(
                        Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(bottom = pageEnd()), verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        item { Text(component.license, style = CabType.heading) }
                        items(state.paragraphs, contentType = { "note" }) { Text(it, style = CabType.note, color = Cab.colors.inkQuiet) }
                        if (component.modules.isNotEmpty()) {
                            item { SectionTitle(stringResource(R.string.licenses_modules)) }
                            items(component.modules, contentType = { "note" }) { Text(it, style = CabType.note, color = Cab.colors.inkQuiet) }
                        }
                    }
                }
            }
        }
    }
}
