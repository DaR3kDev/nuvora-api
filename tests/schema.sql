CREATE TABLE `accounts` (
  `id` text PRIMARY KEY NOT NULL,
  `name` text NOT NULL,
  `type` text NOT NULL,
  `initial_balance` integer DEFAULT 0 NOT NULL, `user_id` text REFERENCES auth_users(id), `archived` integer DEFAULT false NOT NULL, `credit_limit` integer, `cutoff_day` integer, `payment_day` integer,
  CONSTRAINT "accounts_type" CHECK("accounts"."type" IN ('cash', 'bank', 'savings', 'card'))
);
CREATE TABLE `categories` (
  `id` text PRIMARY KEY NOT NULL,
  `name` text NOT NULL,
  `type` text NOT NULL,
  `icon` text NOT NULL, `user_id` text REFERENCES auth_users(id), `salary_part` text, `monthly_limit` integer,
  CONSTRAINT "categories_type" CHECK("categories"."type" IN ('income', 'expense'))
);
CREATE TABLE `transactions` (
  `id` text PRIMARY KEY NOT NULL,
  `type` text NOT NULL,
  `amount` integer NOT NULL,
  `account_id` text NOT NULL,
  `category_id` text NOT NULL,
  `note` text DEFAULT '' NOT NULL,
  `date` text NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL, `user_id` text REFERENCES auth_users(id), `installments` integer DEFAULT 1 NOT NULL,
  FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`category_id`) REFERENCES `categories`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "transactions_type" CHECK("transactions"."type" IN ('income', 'expense')),
  CONSTRAINT "transactions_amount" CHECK("transactions"."amount" > 0)
);
CREATE TABLE `auth_credentials` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `account_id` text NOT NULL,
  `provider_id` text NOT NULL,
  `password` text,
  `access_token` text,
  `refresh_token` text,
  `id_token` text,
  `access_token_expires_at` integer,
  `refresh_token_expires_at` integer,
  `scope` text,
  `created_at` integer NOT NULL,
  `updated_at` integer NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE cascade
);
CREATE TABLE `pocket_movements` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `type` text NOT NULL,
  `origin` text NOT NULL,
  `amount` integer NOT NULL,
  `from_pocket_id` text,
  `to_pocket_id` text,
  `source_transaction_id` text,
  `note` text DEFAULT '' NOT NULL,
  `date` text NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`from_pocket_id`) REFERENCES `pockets`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`to_pocket_id`) REFERENCES `pockets`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "pocket_movements_amount" CHECK("pocket_movements"."amount" > 0),
  CONSTRAINT "pocket_movements_origin" CHECK("pocket_movements"."origin" IN ('manual', 'schedule', 'income', 'reversal')),
  CONSTRAINT "pocket_movements_pockets" CHECK(("pocket_movements"."type" = 'deposit' AND "pocket_movements"."from_pocket_id" IS NULL AND "pocket_movements"."to_pocket_id" IS NOT NULL)
        OR ("pocket_movements"."type" = 'withdrawal' AND "pocket_movements"."from_pocket_id" IS NOT NULL AND "pocket_movements"."to_pocket_id" IS NULL)
        OR ("pocket_movements"."type" = 'transfer' AND "pocket_movements"."from_pocket_id" IS NOT NULL AND "pocket_movements"."to_pocket_id" IS NOT NULL
          AND "pocket_movements"."from_pocket_id" <> "pocket_movements"."to_pocket_id"))
);
CREATE TABLE `pockets` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `account_id` text NOT NULL,
  `name` text NOT NULL,
  `description` text DEFAULT '' NOT NULL,
  `goal_amount` integer,
  `deadline` text,
  `status` text DEFAULT 'active' NOT NULL,
  `auto_amount` integer,
  `auto_day` integer,
  `auto_since` text,
  `income_percent` integer DEFAULT 0 NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "pockets_status" CHECK("pockets"."status" IN ('active', 'paused', 'completed', 'archived')),
  CONSTRAINT "pockets_goal" CHECK("pockets"."goal_amount" IS NULL OR "pockets"."goal_amount" > 0),
  CONSTRAINT "pockets_auto" CHECK(("pockets"."auto_amount" IS NULL AND "pockets"."auto_day" IS NULL AND "pockets"."auto_since" IS NULL)
        OR ("pockets"."auto_amount" > 0 AND "pockets"."auto_day" IS NOT NULL AND "pockets"."auto_day" BETWEEN 1 AND 28 AND "pockets"."auto_since" IS NOT NULL)),
  CONSTRAINT "pockets_percent" CHECK("pockets"."income_percent" BETWEEN 0 AND 100)
);
CREATE TABLE `auth_sessions` (
  `id` text PRIMARY KEY NOT NULL,
  `token` text NOT NULL,
  `user_id` text NOT NULL,
  `expires_at` integer NOT NULL,
  `ip_address` text,
  `user_agent` text,
  `created_at` integer NOT NULL,
  `updated_at` integer NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE cascade
);
CREATE TABLE `auth_users` (
  `id` text PRIMARY KEY NOT NULL,
  `name` text NOT NULL,
  `email` text NOT NULL,
  `email_verified` integer DEFAULT false NOT NULL,
  `image` text,
  `created_at` integer NOT NULL,
  `updated_at` integer NOT NULL
, `username` text, `month_start` integer DEFAULT 1 NOT NULL);
CREATE TABLE `auth_verifications` (
  `id` text PRIMARY KEY NOT NULL,
  `identifier` text NOT NULL,
  `value` text NOT NULL,
  `expires_at` integer NOT NULL,
  `created_at` integer NOT NULL,
  `updated_at` integer NOT NULL
);
CREATE TABLE `salary_parts` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `name` text NOT NULL,
  `percent` integer NOT NULL,
  `kind` text NOT NULL,
  `pocket_id` text,
  `position` integer NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`pocket_id`) REFERENCES `pockets`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "salary_parts_percent" CHECK("salary_parts"."percent" BETWEEN 1 AND 100),
  CONSTRAINT "salary_parts_kind" CHECK("salary_parts"."kind" IN ('spend', 'save'))
);
CREATE TABLE "salary_plans" (
  `user_id` text PRIMARY KEY NOT NULL,
  `salary` integer,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "salary_plans_salary" CHECK("salary_plans"."salary" IS NULL OR "salary_plans"."salary" > 0)
);
CREATE TABLE `recurring_transactions` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `type` text NOT NULL,
  `amount` integer NOT NULL,
  `account_id` text NOT NULL,
  `category_id` text NOT NULL,
  `note` text DEFAULT '' NOT NULL,
  `frequency` text NOT NULL,
  `start_date` text NOT NULL,
  `next_date` text NOT NULL,
  `active` integer DEFAULT true NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`category_id`) REFERENCES `categories`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "recurring_type" CHECK("recurring_transactions"."type" IN ('income', 'expense')),
  CONSTRAINT "recurring_amount" CHECK("recurring_transactions"."amount" > 0),
  CONSTRAINT "recurring_frequency" CHECK("recurring_transactions"."frequency" IN ('weekly', 'fortnight', 'monthly', 'yearly'))
);
CREATE TABLE `transfers` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `amount` integer NOT NULL,
  `from_account_id` text NOT NULL,
  `to_account_id` text NOT NULL,
  `note` text DEFAULT '' NOT NULL,
  `date` text NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`from_account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`to_account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "transfers_amount" CHECK("transfers"."amount" > 0),
  CONSTRAINT "transfers_accounts" CHECK("transfers"."from_account_id" <> "transfers"."to_account_id")
);
CREATE TABLE `auth_rate_limits` (
  `id` text PRIMARY KEY NOT NULL,
  `key` text NOT NULL,
  `count` integer NOT NULL,
  `last_request` integer NOT NULL
);
CREATE TABLE `debt_payments` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `debt_id` text NOT NULL,
  `amount` integer NOT NULL,
  `account_id` text,
  `date` text NOT NULL,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`debt_id`) REFERENCES `debts`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "debt_payments_amount" CHECK("debt_payments"."amount" > 0)
);
CREATE TABLE `debts` (
  `id` text PRIMARY KEY NOT NULL,
  `user_id` text NOT NULL,
  `kind` text NOT NULL,
  `person` text NOT NULL,
  `amount` integer NOT NULL,
  `account_id` text,
  `note` text DEFAULT '' NOT NULL,
  `date` text NOT NULL,
  `due_date` text,
  `created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action,
  FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
  CONSTRAINT "debts_kind" CHECK("debts"."kind" IN ('owe', 'lent')),
  CONSTRAINT "debts_amount" CHECK("debts"."amount" > 0)
);
CREATE TABLE `auth_recovery_codes` (
  `user_id` text PRIMARY KEY NOT NULL,
  `hash` text NOT NULL,
  `created_at` integer NOT NULL,
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE cascade
);
CREATE TABLE `quiet_days` (
  `user_id` text NOT NULL,
  `date` text NOT NULL,
  PRIMARY KEY(`user_id`, `date`),
  FOREIGN KEY (`user_id`) REFERENCES `auth_users`(`id`) ON UPDATE no action ON DELETE no action
);
CREATE INDEX `transactions_date` ON `transactions` (`date`);
CREATE INDEX `transactions_account` ON `transactions` (`account_id`);
CREATE INDEX `transactions_category` ON `transactions` (`category_id`);
CREATE INDEX `auth_credentials_user` ON `auth_credentials` (`user_id`);
CREATE INDEX `pocket_movements_user` ON `pocket_movements` (`user_id`);
CREATE INDEX `pocket_movements_from` ON `pocket_movements` (`from_pocket_id`);
CREATE INDEX `pocket_movements_to` ON `pocket_movements` (`to_pocket_id`);
CREATE INDEX `pocket_movements_source` ON `pocket_movements` (`source_transaction_id`);
CREATE INDEX `pockets_user` ON `pockets` (`user_id`);
CREATE INDEX `pockets_account` ON `pockets` (`account_id`);
CREATE UNIQUE INDEX `auth_sessions_token_unique` ON `auth_sessions` (`token`);
CREATE INDEX `auth_sessions_user` ON `auth_sessions` (`user_id`);
CREATE UNIQUE INDEX `auth_users_email_unique` ON `auth_users` (`email`);
CREATE INDEX `auth_verifications_identifier` ON `auth_verifications` (`identifier`);
CREATE INDEX `accounts_user` ON `accounts` (`user_id`);
CREATE INDEX `categories_user` ON `categories` (`user_id`);
CREATE INDEX `transactions_user_date` ON `transactions` (`user_id`,`date`);
CREATE INDEX `salary_parts_user` ON `salary_parts` (`user_id`);
CREATE INDEX `recurring_user` ON `recurring_transactions` (`user_id`);
CREATE INDEX `recurring_account` ON `recurring_transactions` (`account_id`);
CREATE INDEX `recurring_category` ON `recurring_transactions` (`category_id`);
CREATE INDEX `transfers_user_date` ON `transfers` (`user_id`,`date`);
CREATE INDEX `transfers_from` ON `transfers` (`from_account_id`);
CREATE INDEX `transfers_to` ON `transfers` (`to_account_id`);
CREATE UNIQUE INDEX `auth_rate_limits_key_unique` ON `auth_rate_limits` (`key`);
CREATE UNIQUE INDEX `auth_users_username_unique` ON `auth_users` (`username`);
CREATE INDEX `debt_payments_user` ON `debt_payments` (`user_id`);
CREATE INDEX `debt_payments_debt` ON `debt_payments` (`debt_id`);
CREATE INDEX `debt_payments_account` ON `debt_payments` (`account_id`);
CREATE INDEX `debts_user` ON `debts` (`user_id`);
CREATE INDEX `debts_account` ON `debts` (`account_id`);
CREATE INDEX `transactions_balance` ON `transactions` (`account_id`,`type`,`amount`);
