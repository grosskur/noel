CREATE TABLE Users (
  id INT
);
create Or Replace VIEW Public.ActiveUsers AS select 1;
CREATE UNIQUE INDEX IF NOT EXISTS Users_Email_Idx ON Users (email);
Create Function MySchema.DoThing() returns int as $$ select 1 $$ language sql;
FUNCTION Bare_Fn
CREATE SEQUENCE Seq_A;
-- create table commented (x int);
/* create table in_block (x int); */
create table "quoted" (x int);
create table café (x int);
CREATE TRIGGER Trg_Ü BEFORE INSERT ON Users;
CREATE RULE If_Rule AS ON INSERT TO t DO NOTHING;
CREATE DEFAULT Def_X;
create table x
