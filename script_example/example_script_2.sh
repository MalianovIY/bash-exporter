#!/bin/bash

echo '
[
  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": null,
    "group": "app1-group-id_kafka-json_my-prj",
    "topic": "topic-1-POC",
    "partition": 0,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 0,
    "group": "app1-group-id_kafka-json_my-prj",
    "topic": "topic-1-POC",
    "partition": 0,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": null,
    "group": "app1-group-id_kafka-json_my-prj",
    "topic": "topic-1-POC",
    "partition": 0,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },

  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": 193220,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 193220,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": 0,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },

  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": null,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic-3",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 0,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic-3",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": null,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic-3",
    "partition": 4,
    "consumer_id": "consumer_client_id_-1",
    "host": "/10.0.0.2",
    "client_id": "consumer_client_id_"
  },

  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": 179501,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_two",
    "partition": 0,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 179681,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_two",
    "partition": 0,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": 180,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_two",
    "partition": 0,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },

  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": 196366,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 2,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 196366,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 2,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": 0,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_one",
    "partition": 2,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },

  {
    "__name__": "kafka_consumer_current_offset",
    "__value__": 3706279,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_zero",
    "partition": 3,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_log_end_offset",
    "__value__": 3706280,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_zero",
    "partition": 3,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  },
  {
    "__name__": "kafka_consumer_lag",
    "__value__": 1,
    "group": "app2-group_my-prj",
    "topic": "my-prj_topic_num_zero",
    "partition": 3,
    "consumer_id": "consumer_client_id_-2",
    "host": "/10.0.0.1",
    "client_id": "consumer_client_id_"
  }
]
'

exit 0