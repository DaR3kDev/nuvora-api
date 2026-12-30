-- Nobody signs in with an email any more. It cannot be undone, and version 2 stops working with it.
BEGIN;
-- Who has no username could never come back: then this fails, and nothing may be changed.
CREATE TABLE `everybody_has_a_username` (`username` text NOT NULL);
INSERT INTO `everybody_has_a_username` SELECT `username` FROM `auth_users`;
DROP TABLE `everybody_has_a_username`;
DROP INDEX `auth_users_email_unique`;
ALTER TABLE `auth_users` DROP COLUMN `email`;
ALTER TABLE `auth_users` DROP COLUMN `email_verified`;
COMMIT;
