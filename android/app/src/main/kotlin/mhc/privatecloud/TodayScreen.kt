package mhc.privatecloud

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import mhc.privatecloud.logic.Checklist
import mhc.privatecloud.logic.Page

private const val RECENT_COUNT = 5

/**
 * The start of the App: the Items edited last, and in the heading the way to the account. `checklists` is `null` until the
 * database has answered.
 */
@Composable
fun TodayScreen(checklists: List<Checklist>?, syncIcon: @Composable () -> Unit, onOpen: (Page) -> Unit) {
    LazyColumn(contentPadding = PaddingValues(24.dp)) {
        item {
            AreaHeading(stringResource(R.string.area_today)) {
                IconButton(onClick = { onOpen(Page.Account) }) {
                    Icon(painterResource(R.drawable.ic_account), contentDescription = stringResource(R.string.account_title))
                }
                syncIcon()
            }
        }
        if (checklists?.isEmpty() == true) {
            item { Text(stringResource(R.string.today_empty), style = MaterialTheme.typography.bodyLarge) }
        } else if (checklists != null) {
            item {
                Text(
                    stringResource(R.string.today_recent),
                    modifier = Modifier.semantics { heading() },
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            items(checklists.take(RECENT_COUNT), key = { it.id }) { ChecklistRow(it, onOpen) }
        }
    }
}
