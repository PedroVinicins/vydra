import type { UiApiResponse } from '../shared/runtime'
import type { RuntimeState } from '../shared/runtime'

export class ApiError extends Error {
  readonly code: string

  constructor(code: string, message: string) {
    super(message)
    this.name = 'ApiError'
    this.code = code
  }
}

async function send(message: unknown): Promise<unknown> {
  try {
    return await chrome.runtime.sendMessage(message)
  } catch (error) {
    throw new ApiError(
      'HOST_UNAVAILABLE',
      error instanceof Error
        ? error.message
        : 'O service worker da extensão não está disponível. Recarregue a extensão.'
    )
  }
}

export async function apiRequest<T>(command: string, payload: unknown = {}): Promise<T> {
  const response = (await send({
    type: 'VD_API',
    command,
    payload
  })) as UiApiResponse<T> | undefined

  if (!response || typeof response !== 'object') {
    throw new ApiError('MALFORMED_RESPONSE', 'Resposta inválida do service worker.')
  }
  if (!response.ok) {
    throw new ApiError(response.error.code, response.error.message)
  }
  return response.payload
}

export async function getRuntimeState(): Promise<RuntimeState> {
  const state = (await send({ type: 'VD_GET_STATE' })) as RuntimeState | undefined
  if (!state || typeof state !== 'object' || !state.connection) {
    throw new ApiError('MALFORMED_RESPONSE', 'Estado da extensão indisponível.')
  }
  return state
}

export async function connectHost(): Promise<RuntimeState> {
  const response = (await send({ type: 'VD_CONNECT' })) as
    | { ok: true; state: RuntimeState }
    | { ok: false; error: { code: string; message: string }; state: RuntimeState }
    | undefined
  if (!response) throw new ApiError('MALFORMED_RESPONSE', 'Resposta inválida ao conectar.')
  if (!response.ok) throw new ApiError(response.error.code, response.error.message)
  return response.state
}

export async function disconnectHost(): Promise<void> {
  await send({ type: 'VD_DISCONNECT' })
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message
  if (error instanceof Error) return error.message
  return 'Ocorreu um erro inesperado.'
}
