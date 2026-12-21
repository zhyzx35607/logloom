# 请求上下文

- 标识字段：request\_id
- 标识值：smokeReqContext2026122117
- 排列方式：按日志时间排序；同一时间按来源和行号排列，无时间记录置后（仅使用可解析时间戳，不校正服务间时钟偏差）
- 匹配记录：7

## 记录 1

- 时间：2026\-12\-21T10:00:01Z
- 级别：INFO
- 来源：worker\.jsonl
- 原始行号：1

```
{"timestamp": "2026-12-21T10:00:01Z", "level": "INFO", "request_id": "smokeReqContext2026122117", "service": "orders", "message": "WORKER_EARLY_MARKER"}
```

## 记录 2

- 时间：2026\-12\-21T10:00:02Z
- 级别：INFO
- 来源：api\.jsonl
- 原始行号：2

```
{"timestamp": "2026-12-21T10:00:02Z", "level": "INFO", "request_id": "smokeReqContext2026122117", "service": "gateway", "message": "API_TIED_MARKER"}
```

## 记录 3

- 时间：2026\-12\-21T10:00:02Z
- 级别：WARN
- 来源：worker\.jsonl
- 原始行号：2

```
{"timestamp": "2026-12-21T10:00:02Z", "level": "WARN", "request_id": "smokeReqContext2026122117", "service": "orders", "message": "WORKER_TIED_MARKER"}
```

## 记录 4

- 时间：2026\-12\-21T10:00:04Z
- 级别：INFO
- 来源：api\.jsonl
- 原始行号：1

```
{"timestamp": "2026-12-21T10:00:04Z", "level": "INFO", "request_id": "smokeReqContext2026122117", "service": "gateway", "message": "API_LATE_MARKER"}
```

## 记录 5

- 时间：2026\-12\-21T10:00:09Z
- 级别：ERROR
- 来源：api\.jsonl
- 原始行号：4

```
{"timestamp": "2026-12-21T10:00:09Z", "level": "ERROR", "request_id": "smokeReqContext2026122117", "service": "gateway", "message": "REQUEST_CONTEXT_ANCHOR diagnostic target"}
```

## 记录 6

- 时间：2026\-12\-21T10:00:12Z
- 级别：INFO
- 来源：worker\.jsonl
- 原始行号：3

```
{"timestamp": "2026-12-21T10:00:12Z", "level": "INFO", "request_id": "smokeReqContext2026122117", "service": "orders", "message": "WORKER_LATE_MARKER"}
```

## 记录 7

- 时间：无时间戳
- 级别：WARN
- 来源：api\.jsonl
- 原始行号：3

```
{"level": "WARN", "request_id": "smokeReqContext2026122117", "service": "gateway", "message": "UNDATED_MARKER"}
```
