INSERT INTO accounts (id, name, type, user_id) SELECT 'a' || id, 'Banco', 'bank', id FROM auth_users;
INSERT INTO accounts (id, name, type, user_id) SELECT 'b' || id, 'Efectivo', 'cash', id FROM auth_users;
INSERT INTO categories (id, name, type, icon, user_id) SELECT 'c' || id, 'Otra', 'expense', 'other', id FROM auth_users;
INSERT INTO transactions (id, type, amount, account_id, category_id, date, user_id)
  SELECT 't' || id, 'expense', 1000, 'a' || id, 'c' || id, '2025-12-29', id FROM auth_users;
INSERT INTO transfers (id, user_id, amount, from_account_id, to_account_id, date)
  SELECT 'f' || id, id, 1000, 'a' || id, 'b' || id, '2025-12-29' FROM auth_users;
INSERT INTO recurring_transactions (id, user_id, type, amount, account_id, category_id, frequency, start_date, next_date)
  SELECT 'r' || id, id, 'expense', 1000, 'a' || id, 'c' || id, 'monthly', '2025-12-29', '2026-01-29' FROM auth_users;
INSERT INTO pockets (id, user_id, account_id, name) SELECT 'p' || id, id, 'a' || id, 'Viaje' FROM auth_users;
INSERT INTO pocket_movements (id, user_id, type, origin, amount, to_pocket_id, date)
  SELECT 'm' || id, id, 'deposit', 'manual', 1000, 'p' || id, '2025-12-29' FROM auth_users;
INSERT INTO salary_plans (user_id, salary) SELECT id, 1000 FROM auth_users;
INSERT INTO salary_parts (id, user_id, name, percent, kind, pocket_id, position)
  SELECT 's' || id, id, 'Ahorro', 20, 'save', 'p' || id, 0 FROM auth_users;
INSERT INTO debts (id, user_id, kind, person, amount, account_id, date)
  SELECT 'd' || id, id, 'owe', 'Luz', 1000, 'a' || id, '2025-12-29' FROM auth_users;
INSERT INTO debt_payments (id, user_id, debt_id, amount, account_id, date)
  SELECT 'q' || id, id, 'd' || id, 500, 'a' || id, '2025-12-29' FROM auth_users;
INSERT INTO quiet_days (user_id, date) SELECT id, '2025-12-29' FROM auth_users;
