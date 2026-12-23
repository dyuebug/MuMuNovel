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
  const cards = data ? [
    ['活动任务', data.tasks.active == null ? '不可用' : data.tasks.active + ' / ' + data.tasks.limits.global,
      '拒绝 ' + data.tasks.rejected + ' 次 · SSE 订阅 ' + data.tasks.sse_subscriptions],
    ['模型调用', data.model.in_flight + ' / ' + data.tasks.limits.model,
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
          <Typography.Text type="secondary">
            {sample ? '采样于 ' + sample.time : '等待采样'} · 每 5 秒刷新
          </Typography.Text>
        </Space>
        <Button icon={<ReloadOutlined />} onClick={() => setRefresh(value => value + 1)}>刷新指标</Button>
      </Space>
      {failed && <Alert type="warning" showIcon message={sample ? "指标读取失败，显示的是上次成功采样的数据。" : "指标暂不可用，稍后将自动重试。"} />}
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
        共享模式的活动任务包含所有实例。其余指标来自当前实例，累计值在进程重启后清零。
      </Typography.Text>
    </Card>
  );
}
