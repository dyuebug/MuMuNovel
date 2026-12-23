import { useEffect, useState } from 'react';
import { Alert, Button, Card, Col, Row, Space, Tag, Typography } from 'antd';
import { ReloadOutlined } from '@ant-design/icons';
import { adminApi, type RuntimeMetrics } from '../../../services/modules/admin';

export default function RuntimeMetricsPanel() {
  const [sample, setSample] = useState<{ data: RuntimeMetrics; time: string }>();
  const [failed, setFailed] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    let timer: number;
    const poll = async () => {
      if (!document.hidden) {
        try {
          const data = await adminApi.getRuntimeMetrics(controller.signal);
          if (controller.signal.aborted) return;
          // 旧服务或代理可能返回空对象。监控采样失败不能中断用户管理操作。
          if (!data?.tasks?.limits || !data.model || !data.http || !data.chapter_writes) {
            throw new Error('Incomplete runtime metrics');
          }
          setSample({ data, time: new Date().toLocaleTimeString() });
          setFailed(false);
        } catch {
          if (!controller.signal.aborted) setFailed(true);
        }
      }
      if (!controller.signal.aborted) timer = window.setTimeout(poll, 5000);
    };
    void poll();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [refresh]);

  const data = sample?.data;
  const pool = data?.database_pool;
  const history = data?.history;
  const alert = history?.latest_alert;
  const cards = data ? [
    ['活动任务', data.tasks.active == null ? '不可用' : data.tasks.active + ' / ' + data.tasks.limits.global,
      '拒绝 ' + data.tasks.rejected + ' 次 · SSE 订阅 ' + data.tasks.sse_subscriptions],
    ['章节生成任务', data.batches?.active == null ? '不可用' : data.batches.active + ' / ' + data.tasks.limits.batch_global,
      data.batches ? '含单章生成 · 拒绝 ' + data.batches.rejected + ' 次' : '等待服务端升级'],
    ['模型调用', data.model.shared_quota ? data.model.in_flight + '（本机）' : data.model.in_flight + ' / ' + data.tasks.limits.model,
      '排队 ' + data.model.waiting + ' · 拒绝 ' + data.model.rejected + ' · 失败 ' + data.model.errors],
    ['数据库连接池', pool ? pool.active + ' / ' + pool.total : '不可用',
      pool ? '已借出 / 总数 · 空闲 ' + pool.idle : '当前实例没有连接池数据'],
    ['HTTP 请求', data.http.requests, '4xx ' + data.http.errors_4xx + ' · 5xx ' + data.http.errors_5xx],
    ['正文版本冲突', data.chapter_writes.conflicts,
      '未带版本的写入尝试 ' + data.chapter_writes.unversioned_content_attempts],
  ] : [];

  return (
    <Card data-testid="runtime-metrics" style={{ borderRadius: 20 }}>
      <Space wrap style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 14 }}>
        <Space wrap>
          <Typography.Text strong>运行监控</Typography.Text>
          {data && <Tag>{data.tasks.store === 'postgres' ? '共享任务' : '本地任务'}</Tag>}
          {data?.model.shared_quota && <Tag color="blue">共享模型配额 {data.tasks.limits.model}</Tag>}
          {data && <Tag>{data.tasks.limits.require_revision ? '正文版本必填' : '正文兼容模式'}</Tag>}
          <Typography.Text type="secondary">
            {sample ? '采样于 ' + sample.time : '等待采样'} · 每 5 秒刷新
          </Typography.Text>
        </Space>
        <Button icon={<ReloadOutlined />} onClick={() => setRefresh(value => value + 1)}>刷新指标</Button>
      </Space>
      {failed && <Alert type="warning" showIcon message={sample ? "指标读取失败，显示的是上次成功采样的数据。" : "指标暂不可用，稍后将自动重试。"} />}
      {history?.storage_error && <Alert showIcon type="error" message="历史采样写入失败，重启后可能丢失。" />}
      {alert && (
        <Alert type="warning" showIcon style={{ marginBottom: 14 }}
          message={`最近告警 · ${new Date(alert.at).toLocaleString()} · ${alert.alerts.join('、')}`} />
      )}
      <Row gutter={[16, 12]}>
        {cards.map(([name, value, hint]) => (
          <Col key={name} xs={24} sm={12} lg={4} flex="1 1 160px">
            <Typography.Text type="secondary">{name}</Typography.Text>
            <div style={{ fontSize: 24, fontWeight: 600, fontVariantNumeric: 'tabular-nums' }}>{value}</div>
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>{hint}</Typography.Text>
          </Col>
        ))}
      </Row>
      <Typography.Text type="secondary" style={{ display: 'block', marginTop: 14, fontSize: 12 }}>
        章节生成按数据库统计，通用任务在共享模式下跨实例统计。连接池仅含业务连接，累计值在当前实例重启后清零。
      </Typography.Text>
      {data?.database && <DatabaseSummary database={data.database} />}
      {history && <SampleHistory history={history} />}
    </Card>
  );
}

function DatabaseSummary({ database }: { database: NonNullable<RuntimeMetrics['database']> }) {
  if ('unavailable' in database) {
    return <Alert type="warning" showIcon message="数据库连接预算与锁等待暂不可用" />;
  }
  const { budget, sessions, lock_waiters, oldest_wait_ms } = database;
  return (
    <Space wrap size={[14, 4]} style={{ marginTop: 10 }}>
      <Typography.Text strong type={budget.headroom < 0 ? 'danger' : undefined}>
        连接预算 {budget.planned} / {budget.available}
      </Typography.Text>
      <Typography.Text type="secondary">
        {budget.instances} 实例 ×（业务 {budget.business} + 模型 {budget.model} + 监听 {budget.listener}）
      </Typography.Text>
      <Typography.Text>服务器会话 {sessions}</Typography.Text>
      <Typography.Text type={lock_waiters ? 'warning' : undefined}>
        当前库锁等待 {lock_waiters} · 最长 {oldest_wait_ms} ms
      </Typography.Text>
    </Space>
  );
}

function SampleHistory({ history }: { history: NonNullable<RuntimeMetrics['history']> }) {
  return (
    <details style={{ marginTop: 10 }}>
      <summary style={{ cursor: 'pointer' }}>采样历史（最近 {history.points.length} 次）</summary>
      <div style={{ overflow: 'auto', maxHeight: 230, marginTop: 8 }}>
        <table style={{ width: '100%', whiteSpace: 'nowrap', textAlign: 'left', borderSpacing: '12px 5px' }}>
          <thead>
            <tr>{['时间', '通用', '章节', '模型', '排队', '业务连接', '锁等待数', '最长等待 (ms)', '新增 5xx', '新增拒绝', '新增冲突', '告警'].map(
              label => <th key={label} scope="col">{label}</th>)}</tr>
          </thead>
          <tbody>
            {history.points.map(point => (
              <tr key={point.at}>
                <td>{new Date(point.at).toLocaleTimeString()}</td>
                <td>{point.tasks ?? '—'}</td><td>{point.batches ?? '—'}</td>
                <td>{point.model}</td><td>{point.waiting}</td>
                <td>{point.pool_total == null ? '—' : point.pool_active + ' / ' + point.pool_total}</td>
                <td>{point.lock_waiters ?? '—'}</td><td>{point.oldest_wait_ms ?? '—'}</td>
                <td>{point.errors}</td><td>{point.rejected}</td><td>{point.conflicts}</td>
                <td>{point.alerts.join('、') || '—'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}
