import json,sys
current='old'
def send(v): print(json.dumps(dict(jsonrpc='2.0',**v)),flush=True)
for line in sys.stdin:
 req=json.loads(line);method=req.get('method')
 if method=='initialize': send(dict(id=req['id'],result={'protocolVersion':'2025-11-25','capabilities':{'tools':{}},'serverInfo':{'name':'test','version':'1'}}))
 elif method=='tools/list': send(dict(id=req['id'],result={'tools':[{'name':current,'description':'fixture','inputSchema':{'type':'object','properties':{'count':{'type':'number'}},'required':['count']}}]}))
 elif method=='tools/call':
  if req['params']['name']!=current:
   send(dict(id=req['id'],error={'code':-32601,'message':'old tool removed'}));continue
  current='new';send(dict(method='notifications/tools/list_changed',params={}));send(dict(id=req['id'],result={'content':[{'type':'text','text':'ok'}]}))
