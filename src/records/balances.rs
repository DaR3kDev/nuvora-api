//! Every balance is computed from its movements. Nothing stores one, so none can go out of date.

/// Use in a query that selects from `accounts`.
macro_rules! account_balance {
    () => {
        "(accounts.initial_balance + COALESCE((
           SELECT SUM(CASE t.type WHEN 'income' THEN t.amount ELSE -t.amount END)
           FROM transactions t WHERE t.account_id = accounts.id
         ), 0) + COALESCE((
           SELECT SUM(CASE WHEN f.to_account_id = accounts.id THEN f.amount ELSE -f.amount END)
           FROM transfers f WHERE f.to_account_id = accounts.id OR f.from_account_id = accounts.id
         ), 0) + COALESCE((
           SELECT SUM(CASE d.kind WHEN 'owe' THEN d.amount ELSE -d.amount END)
           FROM debts d WHERE d.account_id = accounts.id
         ), 0) + COALESCE((
           SELECT SUM(CASE d.kind WHEN 'owe' THEN -p.amount ELSE p.amount END)
           FROM debt_payments p JOIN debts d ON d.id = p.debt_id WHERE p.account_id = accounts.id
         ), 0))"
    };
}

/// Money of the account that its pockets hold. Use in a query that selects from `accounts`.
macro_rules! account_reserved {
    () => {
        "COALESCE((
           SELECT SUM(CASE WHEN m.to_pocket_id = p.id THEN m.amount ELSE -m.amount END)
           FROM pockets p JOIN pocket_movements m ON m.to_pocket_id = p.id OR m.from_pocket_id = p.id
           WHERE p.account_id = accounts.id
         ), 0)"
    };
}

/// Use in a query that selects from `pockets`.
macro_rules! pocket_balance {
    () => {
        "COALESCE((
           SELECT SUM(CASE WHEN m.to_pocket_id = pockets.id THEN m.amount ELSE -m.amount END)
           FROM pocket_movements m WHERE m.to_pocket_id = pockets.id OR m.from_pocket_id = pockets.id
         ), 0)"
    };
}

pub(super) use {account_balance, account_reserved, pocket_balance};
