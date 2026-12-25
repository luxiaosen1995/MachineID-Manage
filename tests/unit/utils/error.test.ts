import { describe, expect, it } from 'vitest';
import { normalizeCommandError, getGuidValidationError, isValidGuid } from '@/utils';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

describe('normalizeCommandError', () => {
  it('normalizes structured CommandError objects with status and currentGuid', () => {
    const result = normalizeCommandError({
      code: 'sourceChanged',
      message: '源机器码已被外部修改',
      status: 'inconsistent',
      currentGuid: A,
    });
    expect(result).toEqual({
      code: 'sourceChanged',
      message: '源机器码已被外部修改',
      status: 'inconsistent',
      currentGuid: A,
    });
  });

  it('defaults missing or blank code to unknown and fills status/currentGuid null', () => {
    const r1 = normalizeCommandError({ message: '普通失败' });
    expect(r1).toEqual({ code: 'unknown', message: '普通失败', status: null, currentGuid: null });
    const r2 = normalizeCommandError({ code: '   ', message: '空 code' });
    expect(r2.code).toBe('unknown');
  });

  it('handles legacy string rejections and JSON-encoded error strings', () => {
    expect(normalizeCommandError('旧版字符串错误').code).toBe('unknown');
    expect(normalizeCommandError('旧版字符串错误').message).toBe('旧版字符串错误');
    const json = normalizeCommandError(JSON.stringify({ code: 'elevationCancelled', message: '已取消提权' }));
    expect(json.code).toBe('elevationCancelled');
    expect(json.message).toBe('已取消提权');
  });

  it('handles Error instances, null, undefined and objects without message via fallback', () => {
    expect(normalizeCommandError(new Error('标准 Error')).message).toBe('标准 Error');
    expect(normalizeCommandError(undefined, '自定义兜底').message).toBe('自定义兜底');
    expect(normalizeCommandError(null, '自定义兜底').message).toBe('自定义兜底');
    expect(normalizeCommandError(12345, '自定义兜底').message).toBe('自定义兜底');
    expect(normalizeCommandError({ code: 'storageFailed' }, '自定义兜底')).toMatchObject({
      code: 'storageFailed',
      message: '自定义兜底',
    });
    expect(normalizeCommandError({ error: '来自 error 字段' }).message).toBe('来自 error 字段');
  });
});

describe('target GUID precheck (getGuidValidationError)', () => {
  it('accepts normal valid GUID differing from current', () => {
    expect(isValidGuid(A)).toBe(true);
    expect(getGuidValidationError(B.toLowerCase(), A)).toBeNull();
  });

  it('rejects all-zero and all-F GUIDs regardless of case', () => {
    expect(getGuidValidationError('00000000-0000-0000-0000-000000000000')).toContain('全 0');
    expect(getGuidValidationError('ffffffff-ffff-ffff-ffff-ffffffffffff')).toContain('全 F');
  });

  it('rejects target identical to current GUID ignoring case', () => {
    expect(getGuidValidationError(A.toLowerCase(), A.toUpperCase())).toContain('与当前机器码相同');
    expect(getGuidValidationError(A, undefined)).toBeNull();
  });

  it('returns explicit length or format errors for malformed input', () => {
    expect(getGuidValidationError('')).toBeTruthy();
    expect(getGuidValidationError('1234')).toContain('长度');
    expect(getGuidValidationError('ZZZZZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZZZZZZZZZ')).toContain('格式');
  });
});
