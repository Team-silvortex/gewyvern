/// Retiring a binding never removes or renumbers its evidence.
pub fn append<T>(rows: &mut Vec<T>, row: T) -> usize {
    let index = rows.len();
    rows.push(row);
    index
}

// Read each row's final state once, after the host has closed the timeline.
// End the borrow before updating a counter bank that may own these rows.
#[macro_export]
macro_rules! settle {
    ($policy:ident, $bank:ident, $rows:ident.$field:ident[$start:tt..],
        |$i:ident, $row:ident| ($state:expr, $number:expr) => $decision:ident $inspect:block) => {
        for $i in $start..$rows.$field.len() {
            let $row = &mut $rows.$field[$i];
            let $decision = $policy.summary($state, $number);
            $inspect
            $bank.apply($decision);
        }
    };
}
