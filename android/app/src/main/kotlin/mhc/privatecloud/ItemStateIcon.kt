package mhc.privatecloud

import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource

/** The state of one Item of any Module, in a list or beside its heading. Never as a text (docs/design.md). */
@Composable
fun ItemStateIcon(isWaiting: Boolean, hasConflict: Boolean = false) = when {
    hasConflict -> ConflictIcon(stringResource(R.string.item_conflict))
    isWaiting -> Icon(
        painterResource(R.drawable.ic_sync_waiting),
        contentDescription = stringResource(R.string.item_waiting),
        tint = PrivateCloudColors.warning,
    )
    else -> Icon(
        painterResource(R.drawable.ic_sync_done),
        contentDescription = stringResource(R.string.item_synced),
        tint = PrivateCloudColors.ok,
    )
}

/** Marks a place at which the User has to decide. */
@Composable
fun ConflictIcon(description: String) =
    Icon(painterResource(R.drawable.ic_conflict), contentDescription = description, tint = PrivateCloudColors.warning)
