; Declarations shared by the files of the sign-in module only.
%ifndef SIGNIN_INC
%define SIGNIN_INC
API prov_quoted                     ; src/provider_curl.asm: a curl config string
API scfg_update_json, scfg_auth_json, scfg_init_auth
; src/signin.asm
API sg_arena, sg_enc, sg_form, sg_line, sg_post, sg_request, sg_reply, sg_field, sg_record
API sg_set, sg_seti, sg_copy, sg_jwt, sg_millis_plus, sg_number, sg_expiring, sg_ensure
API sg_ok, sg_b64url, sg_gateway, sg_kimi_url
API sutil_truthy, sutil_type_is, sutil_get_str, sutil_json_file, smod_env_value
%endif
%ifndef SIGNIN_INC2
%define SIGNIN_INC2
; src/signin_refresh.asm
API sg_refresh_record, sg_radius_url, sg_radius_credential, sg_radius_failure, sg_tokens
API sg_xai_failure, sg_xai_credential, sg_kimi_token, sg_meta_detail, sg_meta_mint
API sg_chatgpt_grant, sg_codex_token, sg_account_id, sg_domain, sg_copilot_base, sg_copilot
API sg_brief, sg_copilot_exchange, sg_copilot_discover, signin_refresh, sg_supported, sg_is
%endif
