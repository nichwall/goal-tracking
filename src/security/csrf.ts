import { createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import type { FastifyReply, FastifyRequest } from 'fastify';

export const CSRF_COOKIE = 'goal_csrf';
export function makeCsrfToken(secret: Buffer, nonce = randomBytes(32).toString('base64url')): string {
  return `${nonce}.${createHmac('sha256', secret).update(nonce).digest('base64url')}`;
}
export function verifyCsrfToken(secret: Buffer, cookie: string | undefined, token: unknown): boolean {
  if (!cookie || typeof token !== 'string' || token.length > 200) return false;
  const [nonce, signature, extra] = token.split('.');
  if (!nonce || !signature || extra !== undefined || nonce !== cookie) return false;
  const expected = createHmac('sha256', secret).update(nonce).digest();
  let supplied: Buffer;
  try { supplied = Buffer.from(signature, 'base64url'); } catch { return false; }
  return supplied.length === expected.length && timingSafeEqual(supplied, expected);
}
export function issueCsrf(reply: FastifyReply, request: FastifyRequest, secret: Buffer, existingNonce?: string): string {
  const nonce = existingNonce && /^[A-Za-z0-9_-]{40,50}$/.test(existingNonce) ? existingNonce : randomBytes(32).toString('base64url');
  reply.setCookie(CSRF_COOKIE, nonce, { path: '/', httpOnly: true, sameSite: 'strict', secure: request.protocol === 'https', maxAge: 3600 });
  return makeCsrfToken(secret, nonce);
}
export function isSameOrigin(request: FastifyRequest): boolean {
  const origin = request.headers.origin;
  if (origin) {
    try {
      const parsed = new URL(origin);
      if (parsed.host !== request.headers.host || (parsed.protocol !== 'http:' && parsed.protocol !== 'https:')) return false;
    } catch { return false; }
  }
  return request.headers['sec-fetch-site'] !== 'cross-site';
}
