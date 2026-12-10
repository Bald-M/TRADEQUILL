-- schema 16：选品任务看板（#66）。状态列存在 status 里，暂停、取消和异常叠加在 hold 上，
-- 解除后回到原状态；agent 是指定领取的 Agent。
ALTER TABLE ops_tasks ADD COLUMN agent TEXT;
ALTER TABLE ops_tasks ADD COLUMN hold TEXT
    CHECK (hold IS NULL OR hold IN ('paused','cancelled','exception'));
ALTER TABLE ops_tasks ADD COLUMN hold_reason TEXT
    CHECK (hold_reason IS NULL OR hold_reason IN ('sourceError','quotaExhausted','dataMissing','rateExpired'));
ALTER TABLE ops_tasks ADD COLUMN hold_note TEXT;
-- schema 12 的状态是自由文本且没有界面写入；无法识别的一律回到待领取。
UPDATE ops_tasks SET status = 'pending'
WHERE status NOT IN ('pending','screening','pricing','shortlisted','reporting','reviewing',
                     'kept','dropped','undecided','vetting','finalized');
